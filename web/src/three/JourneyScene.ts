import * as THREE from 'three';
import {
  buildPadlock,
  buildSheet,
  buildSwift,
  clamp01,
  COLOR,
  disposeObject,
  easeOut,
  flapSwift,
  lerp,
  paperMaterial,
  range,
  smooth,
  type PadlockRig,
  type SheetRig,
  type SwiftRig,
} from './parts';

interface CameraKey {
  p: number;
  pos: [number, number, number];
  target: [number, number, number];
}

const CAMERA_KEYS: CameraKey[] = [
  { p: 0.0, pos: [0.9, 2.7, 9.2], target: [0, 0.6, 0] },
  { p: 0.2, pos: [1.5, 2.0, 7.3], target: [0, 0.55, 0.05] },
  { p: 0.3, pos: [1.1, 1.75, 6.3], target: [0, 0.62, 0.05] },
  { p: 0.42, pos: [-0.7, 1.55, 5.9], target: [0, 0.62, 0.05] },
  { p: 0.56, pos: [-2.7, 2.55, 7.1], target: [0, 0.8, 0] },
  { p: 0.68, pos: [-2.2, 2.65, 7.7], target: [0, 0.88, 0] },
  { p: 0.82, pos: [0.9, 2.9, 9.7], target: [0.5, 1.15, 0] },
  { p: 1.0, pos: [1.2, 3.0, 10.5], target: [0.7, 1.25, 0] },
];

interface SwiftKey {
  p: number;
  pos: [number, number, number];
  yaw: number;
  roll: number;
}

/* The swift stays on the right of the frame and below the section heading:
   it flies in beside the drop, circles the lock, meets the stack, then
   follows the ribbon out. */
const SWIFT_KEYS: SwiftKey[] = [
  { p: 0.0, pos: [4.5, 0.95, -1.6], yaw: 0.7, roll: -0.2 },
  { p: 0.14, pos: [1.7, 1.0, -0.5], yaw: 0.45, roll: 0.22 },
  { p: 0.3, pos: [1.6, 1.05, -0.7], yaw: 0.6, roll: -0.12 },
  { p: 0.44, pos: [1.9, 1.0, -0.9], yaw: 0.5, roll: -0.3 },
  { p: 0.58, pos: [2.45, 1.05, -1.0], yaw: 0.3, roll: 0.2 },
  { p: 0.72, pos: [2.45, 1.2, -1.2], yaw: 0.7, roll: 0.3 },
  { p: 0.86, pos: [2.5, 1.8, -1.2], yaw: 0.4, roll: -0.3 },
  { p: 1.0, pos: [6.1, 1.7, -2.0], yaw: 0.3, roll: -0.2 },
];

function sampleCamera(p: number): { pos: [number, number, number]; target: [number, number, number] } {
  const keys = CAMERA_KEYS;
  let index = 0;
  while (index < keys.length - 2 && p > keys[index + 1].p) index += 1;
  const a = keys[index];
  const b = keys[index + 1];
  const t = smooth(range(p, a.p, b.p));
  return {
    pos: [lerp(a.pos[0], b.pos[0], t), lerp(a.pos[1], b.pos[1], t), lerp(a.pos[2], b.pos[2], t)],
    target: [lerp(a.target[0], b.target[0], t), lerp(a.target[1], b.target[1], t), lerp(a.target[2], b.target[2], t)],
  };
}

function sampleSwift(p: number): SwiftKey {
  const keys = SWIFT_KEYS;
  let index = 0;
  while (index < keys.length - 2 && p > keys[index + 1].p) index += 1;
  const a = keys[index];
  const b = keys[index + 1];
  const t = smooth(range(p, a.p, b.p));
  return {
    p,
    pos: [lerp(a.pos[0], b.pos[0], t), lerp(a.pos[1], b.pos[1], t), lerp(a.pos[2], b.pos[2], t)],
    yaw: lerp(a.yaw, b.yaw, t),
    roll: lerp(a.roll, b.roll, t),
  };
}

interface StackSheet {
  rig: SheetRig;
  x: number;
  y: number;
  z: number;
  yaw: number;
}

interface Rail {
  mesh: THREE.Mesh;
}

const UP = new THREE.Vector3(0, 1, 0);

/**
 * The scroll film as live 3D: one file moves through four beats on the page's
 * own ground — Drop, Seal, Shelter, Share. The visitor scrolls; the camera and
 * the objects follow.
 */
export class JourneyScene {
  private readonly renderer: THREE.WebGLRenderer;
  private readonly scene = new THREE.Scene();
  private readonly camera: THREE.PerspectiveCamera;
  private readonly swift: SwiftRig;
  private readonly home: SheetRig;
  private readonly stack: StackSheet[] = [];
  private readonly lock: PadlockRig;
  private readonly pulse: THREE.Mesh;
  private readonly pulseMaterial: THREE.MeshBasicMaterial;
  private readonly rails: Rail[] = [];
  private readonly topRing: THREE.Mesh;
  private readonly ribbon: THREE.Mesh;
  private readonly ribbonCurve: THREE.CatmullRomCurve3;
  private readonly ribbonTotal: number;
  private readonly ribbonHead: THREE.Mesh;
  private readonly resizeObserver: ResizeObserver;
  private wide = true;
  private progress = 0;
  private time = 0;
  private raf = 0;
  private last = 0;
  private active = false;
  private disposed = false;

  constructor(
    private readonly canvas: HTMLCanvasElement,
    options: { reducedMotion?: boolean } = {},
  ) {
    const reduced = options.reducedMotion ?? false;

    this.renderer = new THREE.WebGLRenderer({
      canvas,
      alpha: true,
      antialias: true,
      powerPreference: 'high-performance',
    });
    this.renderer.setClearColor(0x000000, 0);
    this.renderer.toneMapping = THREE.ACESFilmicToneMapping;
    this.renderer.toneMappingExposure = 1.04;
    this.renderer.shadowMap.enabled = true;
    this.renderer.shadowMap.type = THREE.PCFSoftShadowMap;
    this.camera = new THREE.PerspectiveCamera(34, 1, 0.1, 90);

    const hemi = new THREE.HemisphereLight(0xffc7a0, 0x0b0c0f, 0.58);
    this.scene.add(hemi);

    const key = new THREE.DirectionalLight(0xffe2c6, 2.7);
    key.position.set(-4.5, 8.5, 6);
    key.target.position.set(0, 0.8, 0);
    key.castShadow = true;
    key.shadow.mapSize.set(2048, 2048);
    key.shadow.camera.left = -7.5;
    key.shadow.camera.right = 7.5;
    key.shadow.camera.top = 7;
    key.shadow.camera.bottom = -6;
    key.shadow.camera.near = 0.5;
    key.shadow.camera.far = 28;
    key.shadow.bias = -0.0004;
    key.shadow.normalBias = 0.025;
    key.shadow.radius = 4;
    this.scene.add(key, key.target);

    const rim = new THREE.DirectionalLight(0xff8a55, 0.85);
    rim.position.set(6, 3, -6);
    this.scene.add(rim);

    /* Shadow floor on the page's own carbon ground. */
    const floor = new THREE.Mesh(
      new THREE.PlaneGeometry(60, 60),
      new THREE.ShadowMaterial({ color: 0x000000, opacity: 0.52 }),
    );
    floor.rotation.x = -Math.PI / 2;
    floor.receiveShadow = true;
    this.scene.add(floor);

    /* Plinth. */
    const plinth = new THREE.Group();
    const plinthBody = new THREE.Mesh(
      new THREE.CylinderGeometry(1.25, 1.42, 0.24, 72),
      new THREE.MeshStandardMaterial({ color: 0x15171d, roughness: 0.52, metalness: 0.4 }),
    );
    plinthBody.position.y = 0.12;
    plinthBody.castShadow = true;
    plinthBody.receiveShadow = true;
    plinth.add(plinthBody);

    const emberRing = new THREE.Mesh(
      new THREE.TorusGeometry(1.02, 0.013, 8, 96),
      new THREE.MeshStandardMaterial({
        color: COLOR.ember,
        emissive: COLOR.ember,
        emissiveIntensity: 0.75,
        roughness: 0.4,
        metalness: 0.2,
      }),
    );
    emberRing.rotation.x = Math.PI / 2;
    emberRing.position.y = 0.246;
    plinth.add(emberRing);

    const outerRing = new THREE.Mesh(
      new THREE.TorusGeometry(1.37, 0.012, 8, 96),
      new THREE.MeshStandardMaterial({ color: 0x3a3f4b, roughness: 0.35, metalness: 0.6 }),
    );
    outerRing.rotation.x = Math.PI / 2;
    outerRing.position.y = 0.07;
    plinth.add(outerRing);
    this.scene.add(plinth);

    /* The one file. */
    this.home = buildSheet(COLOR.ember, 0.74, 1.0);
    this.scene.add(this.home.group);

    const stackTabs = [COLOR.ink, COLOR.warmGrey, COLOR.ember, COLOR.steelLight, COLOR.ink];
    for (let index = 0; index < 5; index += 1) {
      const rig = buildSheet(stackTabs[index], 0.68, 0.94);
      const angle = (index / 5) * Math.PI * 2 + 0.5;
      this.stack.push({
        rig,
        x: Math.cos(angle) * 0.22,
        z: Math.sin(angle) * 0.22,
        y: 0.29 + index * 0.036,
        yaw: (index - 2) * 0.085,
      });
      this.scene.add(rig.group);
    }

    /* The lock. */
    this.lock = buildPadlock();
    this.scene.add(this.lock.group);

    this.pulseMaterial = new THREE.MeshBasicMaterial({
      color: 0xff8a55,
      transparent: true,
      opacity: 0,
      side: THREE.DoubleSide,
      depthWrite: false,
    });
    this.pulse = new THREE.Mesh(new THREE.RingGeometry(0.42, 0.5, 64), this.pulseMaterial);
    this.pulse.rotation.x = -Math.PI / 2;
    this.pulse.position.y = 0.258;
    this.pulse.visible = false;
    this.scene.add(this.pulse);

    /* The shelter: eight rising steel ribs and an ember ring. */
    const railGeometry = new THREE.BoxGeometry(0.07, 1.7, 0.5);
    const railMaterial = new THREE.MeshStandardMaterial({
      color: 0x2b2f3a,
      roughness: 0.36,
      metalness: 0.58,
    });
    for (let index = 0; index < 8; index += 1) {
      const angle = (index / 8) * Math.PI * 2 + Math.PI / 8;
      const mesh = new THREE.Mesh(railGeometry, railMaterial);
      mesh.position.set(Math.cos(angle) * 1.25, 0.85, Math.sin(angle) * 1.25);
      mesh.rotation.y = -angle;
      mesh.castShadow = true;
      mesh.visible = false;
      this.rails.push({ mesh });
      this.scene.add(mesh);
    }
    this.topRing = new THREE.Mesh(
      new THREE.TorusGeometry(1.25, 0.03, 10, 96),
      new THREE.MeshStandardMaterial({
        color: COLOR.ember,
        emissive: COLOR.ember,
        emissiveIntensity: 0.6,
        roughness: 0.4,
        metalness: 0.25,
      }),
    );
    this.topRing.rotation.x = Math.PI / 2;
    this.topRing.position.y = 1.66;
    this.topRing.visible = false;
    this.scene.add(this.topRing);

    /* The share ribbon. */
    this.ribbonCurve = new THREE.CatmullRomCurve3([
      new THREE.Vector3(0, 0.95, 0),
      new THREE.Vector3(0.25, 1.9, -0.2),
      new THREE.Vector3(-0.85, 2.6, -0.5),
      new THREE.Vector3(0.4, 3.05, -0.8),
      new THREE.Vector3(2.7, 2.4, -1.2),
      new THREE.Vector3(5.4, 3.0, -2.0),
      new THREE.Vector3(9.0, 3.7, -3.1),
    ]);
    const ribbonGeometry = new THREE.TubeGeometry(this.ribbonCurve, 150, 0.03, 8, false);
    this.ribbonTotal = ribbonGeometry.index ? ribbonGeometry.index.count : 0;
    this.ribbon = new THREE.Mesh(
      ribbonGeometry,
      new THREE.MeshStandardMaterial({
        color: COLOR.ember,
        emissive: COLOR.ember,
        emissiveIntensity: 0.5,
        roughness: 0.42,
        metalness: 0.1,
        side: THREE.DoubleSide,
      }),
    );
    this.ribbon.geometry.setDrawRange(0, 0);
    this.ribbon.visible = false;
    this.ribbon.castShadow = false;
    this.scene.add(this.ribbon);

    this.ribbonHead = new THREE.Mesh(
      new THREE.ConeGeometry(0.09, 0.38, 4),
      paperMaterial(COLOR.ember, { emissive: COLOR.ember, emissiveIntensity: 0.85, roughness: 0.4 }),
    );
    this.ribbonHead.visible = false;
    this.ribbonHead.castShadow = true;
    this.scene.add(this.ribbonHead);

    /* The swift. */
    this.swift = buildSwift();
    this.swift.group.scale.setScalar(0.8);
    this.scene.add(this.swift.group);

    this.resizeObserver = new ResizeObserver(() => {
      this.resize();
      if (!this.raf) this.draw();
    });
    this.resizeObserver.observe(canvas);

    this.resize();
    this.update(this.progress, 0);
    this.draw();

    if (reduced) {
      // Static frame only. Nothing animates on its own.
      this.active = false;
    }
  }

  setProgress(progress: number, time?: number): void {
    this.progress = clamp01(progress);
    this.update(this.progress, time ?? this.time);
    if (!this.raf) this.draw();
  }

  start(): void {
    if (this.disposed) return;
    this.active = true;
    if (!this.raf) {
      this.last = performance.now();
      this.raf = requestAnimationFrame(this.tick);
    }
  }

  stop(): void {
    this.active = false;
    if (this.raf) {
      cancelAnimationFrame(this.raf);
      this.raf = 0;
    }
  }

  /** Render one still at `progress` without running the loop. */
  renderOnce(progress?: number): void {
    if (this.disposed) return;
    if (progress !== undefined) {
      this.progress = clamp01(progress);
      this.update(this.progress, 0);
    }
    this.draw();
  }

  private resize(): void {
    const width = this.canvas.clientWidth;
    const height = this.canvas.clientHeight;
    if (!width || !height) return;
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 1.75));
    this.renderer.setSize(width, height, false);
    this.camera.aspect = width / height;
    this.camera.updateProjectionMatrix();
    this.wide = this.camera.aspect >= 0.95;
    this.update(this.progress, this.time);
  }

  private draw(): void {
    if (this.disposed) return;
    this.renderer.render(this.scene, this.camera);
  }

  private tick = (now: number): void => {
    if (this.disposed) return;
    if (!this.active) {
      this.raf = 0;
      return;
    }
    this.raf = requestAnimationFrame(this.tick);
    const dt = Math.min(0.05, Math.max(0.001, (now - this.last) / 1000));
    this.last = now;
    if (document.hidden) return;
    this.time += dt;
    this.update(this.progress, this.time);
    this.draw();
  };

  private update(p: number, t: number): void {
    const wide = this.wide;

    /* Camera. */
    const cam = sampleCamera(p);
    if (wide) {
      this.camera.position.set(cam.pos[0], cam.pos[1], cam.pos[2]);
      this.camera.lookAt(cam.target[0], cam.target[1], cam.target[2]);
    } else {
      this.camera.position.set(cam.pos[0] * 0.8, cam.pos[1] + 0.6, cam.pos[2] * 1.5);
      this.camera.lookAt(cam.target[0], cam.target[1] + 0.55, cam.target[2]);
    }

    /* Beat 1: the sheet drops and lands. */
    const e1 = easeOut(range(p, 0.02, 0.2));
    const tumbling = 1 - e1;
    const hg = this.home.group;
    hg.position.set(
      lerp(1.7, 0, e1) + Math.sin(tumbling * 3.2) * 0.25 * tumbling,
      lerp(4.6, 0.252, e1),
      lerp(-1.4, 0, e1),
    );
    hg.rotation.set(
      (-Math.PI / 2) * e1 + Math.sin(p * 26) * 0.7 * tumbling - 0.35 * tumbling,
      0,
      lerp(1.2, 0.06, e1),
    );
    hg.visible = true;

    /* Beat 3 lifts the stack and the lock above the plinth. */
    const lift = 0.18 * easeOut(range(p, 0.46, 0.64));

    this.stack.forEach((item, index) => {
      const s = easeOut(range(p, 0.43 + index * 0.022, 0.57 + index * 0.022));
      const sheet = item.rig.group;
      sheet.visible = s > 0.001;
      sheet.position.set(item.x * s, lerp(0.12, item.y + lift, s), item.z * s);
      sheet.rotation.set(-Math.PI / 2, 0, item.yaw + (1 - s) * 0.8);
    });

    /* Beat 2: the lock falls and shuts. */
    const p2 = range(p, 0.215, 0.4);
    const e2 = easeOut(p2);
    const lockGroup = this.lock.group;
    const settle = p > 0.4 ? Math.sin(Math.PI * range(p, 0.385, 0.44)) * 0.03 : 0;
    lockGroup.visible = p >= 0.2;
    lockGroup.position.set(
      lerp(-1.3, 0, e2),
      lerp(3.0, 0.52, e2) + lift - settle,
      lerp(-0.8, 0.12, e2),
    );
    lockGroup.rotation.set(0, (1 - e2) * 0.9, (1 - e2) * 0.35);
    this.lock.shackle.position.y = lerp(0.07, 0, smooth(range(p, 0.33, 0.42)));

    const pulseT = range(p, 0.385, 0.5);
    const pulseOn = pulseT > 0 && pulseT < 1;
    this.pulse.visible = pulseOn;
    if (pulseOn) {
      this.pulse.scale.setScalar(1 + pulseT * 2.6);
      this.pulseMaterial.opacity = Math.sin(pulseT * Math.PI) * 0.85;
    } else {
      this.pulseMaterial.opacity = 0;
    }

    /* Beat 3: shelter ribs rise. */
    this.rails.forEach((rail, index) => {
      const s = easeOut(range(p, 0.45 + index * 0.012, 0.6 + index * 0.012));
      rail.mesh.visible = s > 0.001;
      const sy = Math.max(0.001, s);
      rail.mesh.scale.y = sy;
      rail.mesh.position.y = -0.95 + 0.95 * s + 0.85 * sy;
    });
    const ringT = easeOut(range(p, 0.58, 0.67));
    this.topRing.visible = ringT > 0.001;
    this.topRing.scale.setScalar(Math.max(0.001, ringT));

    /* Beat 4: the share ribbon draws out and leaves the frame. */
    const ribbonT = easeOut(range(p, 0.655, 0.9));
    const count = Math.floor((this.ribbonTotal * ribbonT) / 6) * 6;
    this.ribbon.geometry.setDrawRange(0, count);
    this.ribbon.visible = count > 0;
    const headOn = ribbonT > 0.01 && ribbonT < 0.995;
    this.ribbonHead.visible = headOn;
    if (headOn) {
      const u = Math.min(0.999, Math.max(0.001, ribbonT));
      const point = this.ribbonCurve.getPointAt(u);
      const tangent = this.ribbonCurve.getTangentAt(u).normalize();
      this.ribbonHead.position.copy(point);
      this.ribbonHead.quaternion.setFromUnitVectors(UP, tangent);
    }

    /* The swift. */
    const key = sampleSwift(p);
    const bob = Math.sin(t * 0.9 + p * 10) * 0.06 + Math.sin(t * 1.4) * 0.04;
    const sg = this.swift.group;
    sg.position.set(key.pos[0], key.pos[1] + bob, key.pos[2]);
    sg.rotation.set(
      0.06 * Math.sin(t * 0.8),
      key.yaw + 0.2 * Math.sin(t * 0.55 + p * 9),
      key.roll + 0.12 * Math.sin(t * 0.7),
    );
    const glide = 0.55 + 0.45 * Math.sin(t * 0.5 + 0.6);
    flapSwift(
      this.swift,
      0.1 + 0.2 * Math.sin(t * 2.0) * glide,
      0.08 + 0.18 * Math.sin(t * 2.0 - 0.7) * glide,
      0.05 * Math.sin(t * 0.6),
    );
    this.swift.tail.rotation.y = Math.sin(t * 1.0) * 0.14;
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.stop();
    this.resizeObserver.disconnect();
    disposeObject(this.scene);
    this.scene.clear();
    this.home.dispose();
    for (const item of this.stack) item.rig.dispose();
    this.lock.dispose();
    this.swift.dispose();
    this.renderer.dispose();
  }
}
