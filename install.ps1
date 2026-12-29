# Swoopd one-command installer for Windows.
# Uses Docker when the daemon answers, otherwise builds and runs from source.
[CmdletBinding()]
param(
  [ValidateSet('auto', 'docker', 'native')]
  [string]$Mode = 'auto',
  [int]$Port = 0,
  [string]$DataDir = './data'
)

$ErrorActionPreference = 'Stop'

if ($Port -eq 0) {
  if ($env:PORT) { $Port = [int]$env:PORT } else { $Port = 3000 }
}
$BindHost = if ($env:HOST) { $env:HOST } else { '0.0.0.0' }
$PublicUrl = if ($env:PUBLIC_URL) { $env:PUBLIC_URL } else { '' }

$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $Root

function Write-Step([string]$Message) {
  Write-Host ''
  Write-Host "==> $Message" -ForegroundColor Yellow
}

function Invoke-Checked([string]$File, [string[]]$Arguments) {
  & $File @Arguments
  if ($LASTEXITCODE -ne 0) {
    throw "$File $($Arguments -join ' ') failed with exit code $LASTEXITCODE"
  }
}

function Test-Health([int]$Seconds = 120) {
  $url = "http://127.0.0.1:$Port/api/healthcheck"
  for ($i = 0; $i -lt $Seconds; $i++) {
    try {
      $response = Invoke-WebRequest -Uri $url -UseBasicParsing -TimeoutSec 3
      if ($response.StatusCode -eq 200) { return $true }
    } catch {
      # Server is still starting.
    }
    Start-Sleep -Seconds 1
  }
  return $false
}

function Install-Docker {
  $hasCompose = $false
  # A container from an earlier Swoop release can still hold the port.
  & docker rm -f swoop *> $null
  & docker compose version *> $null
  if ($LASTEXITCODE -eq 0) { $hasCompose = $true }
  $hasComposeV1 = [bool](Get-Command docker-compose -ErrorAction SilentlyContinue)

  if ($Port -eq 3000 -and $hasCompose) {
    Write-Step 'Starting Swoopd with Docker Compose'
    $env:PUBLIC_URL = $PublicUrl
    Invoke-Checked 'docker' @('compose', 'up', '-d', '--build')
  } elseif ($Port -eq 3000 -and $hasComposeV1) {
    Write-Step 'Starting Swoopd with docker-compose'
    $env:PUBLIC_URL = $PublicUrl
    Invoke-Checked 'docker-compose' @('up', '-d', '--build')
  } else {
    Write-Step 'Building the Swoopd image'
    Invoke-Checked 'docker' @('build', '-t', 'swoopd:latest', '.')
    & docker rm -f swoopd *> $null
    Write-Step 'Starting the Swoopd container'
    $arguments = @('run', '-d', '--name', 'swoopd', '--restart', 'unless-stopped', '-p', "${Port}:3000", '-v', 'swoopd-data:/data')
    if ($PublicUrl) { $arguments += @('-e', "PUBLIC_URL=$PublicUrl") }
    if ($env:TRUSTED_PROXIES) { $arguments += @('-e', "TRUSTED_PROXIES=$($env:TRUSTED_PROXIES)") }
    if ($env:MAX_UPLOAD_MB) { $arguments += @('-e', "MAX_UPLOAD_MB=$($env:MAX_UPLOAD_MB)") }
    if ($env:FILES_LENGTH) { $arguments += @('-e', "FILES_LENGTH=$($env:FILES_LENGTH)") }
    if ($env:CLEANUP_INTERVAL_SECS) { $arguments += @('-e', "CLEANUP_INTERVAL_SECS=$($env:CLEANUP_INTERVAL_SECS)") }
    $arguments += 'swoopd:latest'
    $containerId = & docker @arguments
    if ($LASTEXITCODE -ne 0) { throw "docker run failed with exit code $LASTEXITCODE" }
    Write-Host "Container started: $containerId"
  }
}

function Install-Native {
  if (-not (Test-Path (Join-Path $Root 'Cargo.toml')) -or -not (Test-Path (Join-Path $Root 'web'))) {
    throw 'Run install.ps1 from the Swoopd source folder (Cargo.toml not found).'
  }
  if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw 'Native mode needs Rust (cargo). Install it from https://rustup.rs or use -Mode docker.'
  }
  if (-not (Get-Command npm.cmd -ErrorAction SilentlyContinue) -and -not (Get-Command npm -ErrorAction SilentlyContinue)) {
    throw 'Native mode needs Node.js 20 or newer (npm). Install it from https://nodejs.org or use -Mode docker.'
  }

  $script:DataPath = if ([System.IO.Path]::IsPathRooted($DataDir)) { $DataDir } else { Join-Path $Root $DataDir }
  New-Item -ItemType Directory -Force -Path $script:DataPath | Out-Null
  $pidFile = Join-Path $script:DataPath 'swoopd.pid'

  if (Test-Path $pidFile) {
    $oldPid = (Get-Content $pidFile -ErrorAction SilentlyContinue | Select-Object -First 1)
    if ($oldPid -and (Get-Process -Id ([int]$oldPid) -ErrorAction SilentlyContinue)) {
      Write-Host "Swoopd is already running (PID $oldPid)."
      return
    }
  }
  $legacyPidFile = Join-Path $script:DataPath 'swoop.pid'
  if (Test-Path $legacyPidFile) {
    $oldPid = (Get-Content $legacyPidFile -ErrorAction SilentlyContinue | Select-Object -First 1)
    if ($oldPid -and (Get-Process -Id ([int]$oldPid) -ErrorAction SilentlyContinue)) {
      throw "An old Swoop process is still running (PID $oldPid). Stop it, then run install.ps1 again."
    }
  }

  Write-Step 'Building the dashboard (npm)'
  Push-Location (Join-Path $Root 'web')
  try {
    if (Test-Path 'package-lock.json') {
      Invoke-Checked 'npm.cmd' @('ci', '--no-audit', '--no-fund')
    } else {
      Invoke-Checked 'npm.cmd' @('install', '--no-audit', '--no-fund')
    }
    Invoke-Checked 'npm.cmd' @('run', 'build')
  } finally {
    Pop-Location
  }

  Write-Step 'Building the Rust server (cargo)'
  Invoke-Checked 'cargo' @('build', '--release', '--locked')

  Write-Step 'Starting Swoopd'
  $env:HOST = $BindHost
  $env:PORT = "$Port"
  $env:DATA_DIR = $script:DataPath
  if ($PublicUrl) { $env:PUBLIC_URL = $PublicUrl }
  $exe = Join-Path $Root 'target\release\swoopd.exe'
  $stdout = Join-Path $script:DataPath 'swoopd.log'
  $stderr = Join-Path $script:DataPath 'swoopd.err.log'
  $process = Start-Process -FilePath $exe -WorkingDirectory $Root -WindowStyle Hidden `
    -RedirectStandardOutput $stdout -RedirectStandardError $stderr -PassThru
  Set-Content -Path $pidFile -Value $process.Id
  Write-Host "Started Swoopd (PID $($process.Id))."
}

Write-Host 'Swoopd installer'

$usedMode = $Mode
if ($Mode -eq 'auto') {
  $docker = Get-Command docker -ErrorAction SilentlyContinue
  $dockerUp = $false
  if ($docker) {
    & docker info *> $null
    $dockerUp = ($LASTEXITCODE -eq 0)
  }
  if ($dockerUp) {
    $usedMode = 'docker'
  } else {
    $usedMode = 'native'
    Write-Host 'Docker is not available, so Swoopd is built from source.'
  }
}

if ($usedMode -eq 'docker') { Install-Docker } else { Install-Native }

Write-Step 'Waiting for the server'
if (-not (Test-Health 120)) {
  Write-Host "error: Swoopd did not answer on port $Port." -ForegroundColor Red
  if ($usedMode -eq 'docker') {
    Write-Host 'Check the container log: docker logs swoopd' -ForegroundColor Red
  } else {
    Write-Host "Check the log: $(Join-Path $script:DataPath 'swoopd.log')" -ForegroundColor Red
  }
  exit 1
}

$base = "http://localhost:$Port"
$initialized = $false
try {
  $setup = Invoke-RestMethod -Uri "http://127.0.0.1:$Port/api/setup" -TimeoutSec 4
  $initialized = [bool]$setup.initialized
} catch {
  # Leave as not initialized; the setup page decides.
}

Write-Host ''
Write-Host "Swoopd is running at $base" -ForegroundColor Green
if ($initialized) {
  Write-Host "Sign in at $base/login"
} else {
  Write-Host "First run: open $base/setup to create your admin account."
}
if ($usedMode -eq 'native') {
  Write-Host "Data folder: $($script:DataPath)"
  Write-Host "Logs: $(Join-Path $script:DataPath 'swoopd.log')"
  Write-Host "Stop: Stop-Process -Id (Get-Content '$(Join-Path $script:DataPath 'swoopd.pid')')"
} else {
  Write-Host 'Stop: docker compose down (or docker stop swoopd)'
}
