import * as THREE from 'three';
import {
  buildSheet,
  buildSwift,
  clamp01,
  COLOR,
  disposeObject,
  flapSwift,
  lerp,
  seeded,
  type SheetRig,
  type SwiftRig,
} from './parts';

export type HeroVariant = 'hero' | 'auth' | 'lost';

export interface HeroSceneOptions {
  variant?: HeroVariant;
  reducedMotion?: boolean;
}

interface WakeSheet {
  rig: SheetRig;
  phase: number;
  spread: number;
  depth: number;
  spin: number;
}

/**
 * The paper swift in free flight. One transparent canvas that sits on the page
 * own ground: no frame, no controls. Used by the landing hero, the auth pages
 * and the 404 page.
 */
export class HeroScene {
  private readonly renderer: THREE.WebGLRenderer;
  private readonly scene = new THREE.Scene();
  private readonly camera: THREE.PerspectiveCamera;
  private readonly swift: SwiftRig;
  private readonly sheets: WakeSheet[] = [];
  private readonly variant: HeroVariant;
  private readonly reduced: boolean;
  private readonly resizeObserver: ResizeObserver;
  private readonly intersection: IntersectionObserver;
  private readonly baseCam = new THREE.Vector3(0, 0.55, 9.5);
  private readonly lookAt = new THREE.Vector3(0, 0.3, 0);
  private readonly pointer = { x: 0, y: 0, tx: 0, ty: 0 };
  private wide = true;
  private time = 0.7;
  private raf = 0;
  private last = 0;
  private active = false;
  private visible = true;
  private disposed = false;

  private readonly onPointerMove = (event: PointerEvent) => {
    if (this.reduced) return;
    this.pointer.tx = clamp01(event.clientX / Math.max(1, window.innerWidth)) * 2 - 1;
    this.pointer.ty = clamp01(event.clientY / Math.max(1, window.innerHeight)) * 2 - 1;
  };

  private readonly onVisibility = () => this.sync();

  constructor(
    private readonly canvas: HTMLCanvasElement,
    options: HeroSceneOptions = {},
  ) {
    this.variant = options.variant ?? 'hero';
    this.reduced = options.reducedMotion ?? false;

    this.renderer = new THREE.WebGLRenderer({
      canvas,
      alpha: true,
      antialias: true,
      powerPreference: 'high-performance',
    });
    this.renderer.setClearColor(0x000000, 0);
    this.renderer.toneMapping = THREE.ACESFilmicToneMapping;
    this.renderer.toneMappingExposure = 1.02;
    this.renderer.shadowMap.enabled = true;
    this.renderer.shadowMap.type = THREE.PCFSoftShadowMap;

    this.camera = new THREE.PerspectiveCamera(34, 1, 0.1, 80);

    const hemi = new THREE.HemisphereLight(0xffc7a0, 0x0b0c0f, 0.62);
    this.scene.add(hemi);

    const key = new THREE.DirectionalLight(0xffe2c6, 2.6);
    key.position.set(-4.5, 8, 6);
    key.target.position.set(1.2, 0, 0);
    key.castShadow = true;
    key.shadow.mapSize.set(2048, 2048);
    key.shadow.camera.left = -8;
    key.shadow.camera.right = 8;
    key.shadow.camera.top = 7;
    key.shadow.camera.bottom = -6;
    key.shadow.camera.near = 0.5;
    key.shadow.camera.far = 26;
    key.shadow.bias = -0.0004;
    key.shadow.normalBias = 0.025;
    key.shadow.radius = 4;
    this.scene.add(key, key.target);

    const rim = new THREE.DirectionalLight(0xff8a55, 0.85);
    rim.position.set(6, 2.5, -6);
    this.scene.add(rim);

    this.swift = buildSwift();
    this.scene.add(this.swift.group);

    const random = seeded(11);
    const tabs = [COLOR.ember, COLOR.ink, COLOR.warmGrey, COLOR.ember, COLOR.steelLight, COLOR.ink, COLOR.ember];
    const count = this.variant === 'lost' ? 2 : this.variant === 'auth' ? 5 : 7;
    for (let index = 0; index < count; index += 1) {
      const rig = buildSheet(tabs[index % tabs.length], 0.4, 0.54);
      this.scene.add(rig.group);
      this.sheets.push({
        rig,
        phase: random() * Math.PI * 2,
        spread: 0.55 + random() * 0.85,
        depth: random(),
        spin: 0.55 + random() * 0.7,
      });
    }

    const floor = new THREE.Mesh(
      new THREE.PlaneGeometry(70, 70),
      new THREE.ShadowMaterial({ color: 0x000000, opacity: 0.46 }),
    );
    floor.rotation.x = -Math.PI / 2;
    floor.position.y = -1.9;
    floor.receiveShadow = true;
    this.scene.add(floor);

    this.resize();
    this.update(0);

    this.resizeObserver = new ResizeObserver(() => {
      this.resize();
      if (!this.raf) this.renderFrame();
    });
    this.resizeObserver.observe(canvas);

    this.intersection = new IntersectionObserver(
      (entries) => {
        this.visible = entries.some((entry) => entry.isIntersecting);
        if (this.visible && !this.raf) this.renderFrame();
        this.sync();
      },
      { rootMargin: '80px' },
    );
    this.intersection.observe(canvas);

    window.addEventListener('pointermove', this.onPointerMove, { passive: true });
    document.addEventListener('visibilitychange', this.onVisibility);
    this.renderFrame();
  }

  /** Begin the flight loop when the canvas is on screen. */
  start(): void {
    this.active = true;
    if (this.reduced) {
      this.update(0);
      this.renderFrame();
      return;
    }
    this.sync();
  }

  stop(): void {
    this.active = false;
    this.sync();
  }

  private sync(): void {
    if (this.disposed || this.reduced) return;
    const shouldRun = this.active && this.visible && !document.hidden;
    if (shouldRun && !this.raf) {
      this.last = performance.now();
      this.raf = requestAnimationFrame(this.tick);
    } else if (!shouldRun && this.raf) {
      cancelAnimationFrame(this.raf);
      this.raf = 0;
    }
  }

  private resize(): void {
    const width = this.canvas.clientWidth;
    const height = this.canvas.clientHeight;
    if (!width || !height) return;
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    this.renderer.setSize(width, height, false);
    this.camera.aspect = width / height;
    this.wide = this.camera.aspect >= (this.variant === 'hero' ? 1.05 : 1.35);
    const z = this.wide ? 9.5 : lerp(13.8, 10.2, clamp01((this.camera.aspect - 0.45) / 0.6));
    this.baseCam.set(0, this.wide ? 0.55 : 1.0, z);
    this.lookAt.set(0, this.wide ? 0.3 : 0.95, 0);
    this.camera.updateProjectionMatrix();
    this.update(0);
  }

  private tick = (now: number): void => {
    if (this.disposed) return;
    if (!this.active || !this.visible || document.hidden) {
      this.raf = 0;
      return;
    }
    this.raf = requestAnimationFrame(this.tick);
    const dt = Math.min(0.05, Math.max(0.001, (now - this.last) / 1000));
    this.last = now;
    this.time += dt;
    this.update(dt);
    this.renderFrame();
  };

  private renderFrame(): void {
    if (this.disposed) return;
    this.renderer.render(this.scene, this.camera);
  }

  private update(dt: number): void {
    const reduce = this.reduced;
    const t = reduce ? 0.7 : this.time;
    const wide = this.wide;
    const variant = this.variant;

    const ease = reduce ? 0 : Math.min(1, dt * 3.5);
    this.pointer.x += (this.pointer.tx - this.pointer.x) * ease;
    this.pointer.y += (this.pointer.ty - this.pointer.y) * ease;

    let scroll = 0;
    if (variant === 'hero' && !reduce) {
      const rect = this.canvas.getBoundingClientRect();
      scroll = clamp01(-rect.top / Math.max(1, rect.height * 0.9));
    }

    const px = reduce || !wide ? 0 : this.pointer.x;
    const py = reduce || !wide ? 0 : this.pointer.y;
    this.camera.position.set(this.baseCam.x + px * 0.45, this.baseCam.y - py * 0.25, this.baseCam.z);
    this.camera.lookAt(this.lookAt.x + px * 0.15, this.lookAt.y - py * 0.08 + scroll * 0.3, this.lookAt.z);

    let baseX: number;
    let baseY: number;
    let baseZ: number;
    let scale: number;
    let yaw: number;
    let ax: number;
    let ay: number;
    let az: number;

    if (variant === 'hero') {
      if (wide) {
        /* The sun sits at about 0.53 of the frame width; fly in front of it. */
        baseX = 0.53 * 2.9 * this.camera.aspect;
        baseY = 0.35;
        baseZ = 0.15;
        scale = 0.92;
        yaw = 0.55;
        ax = 0.5;
        ay = 0.32;
        az = 0.45;
      } else {
        baseX = 0.05;
        baseY = 1.3;
        baseZ = 0;
        scale = 0.7;
        yaw = 0.5;
        ax = 0.3;
        ay = 0.18;
        az = 0.25;
      }
    } else if (variant === 'auth') {
      if (wide) {
        /* Keep the swift inside the right half of the frame at any width. */
        const span = 2.9 * this.camera.aspect;
        baseX = Math.min(2.45, 0.58 * span);
        baseY = 0.4;
        baseZ = 0;
        scale = Math.min(0.85, 0.85 * (this.camera.aspect / 1.5));
        yaw = 0.55;
        ax = 0.35;
        ay = 0.25;
        az = 0.3;
      } else {
        baseX = 0.1;
        baseY = 1.5;
        baseZ = 0;
        /* Tiny canvases (the dashboard sidebar) need a larger bird to read. */
        scale = this.canvas.clientWidth > 0 && this.canvas.clientWidth < 300 ? 0.95 : 0.62;
        yaw = 0.5;
        ax = 0.3;
        ay = 0.16;
        az = 0.2;
      }
    } else if (wide) {
      baseX = 1.95;
      baseY = 0.1;
      baseZ = 0;
      scale = 0.9;
      yaw = 0.5;
      ax = 0.8;
      ay = 0.4;
      az = 0.5;
    } else {
      baseX = 0.05;
      baseY = 1.25;
      baseZ = 0;
      scale = 0.62;
      yaw = 0.5;
      ax = 0.35;
      ay = 0.2;
      az = 0.25;
    }

    const c = t * 0.4;
    const group = this.swift.group;
    const scrollLift = scroll * (wide ? 1.9 : 1.2);
    group.scale.setScalar(scale);
    group.position.set(
      baseX + Math.sin(c) * ax + Math.sin(c * 0.47 + 1.1) * ax * 0.35,
      baseY + Math.sin(c * 1.35 + 0.5) * ay + scrollLift,
      baseZ + Math.cos(c * 0.8) * az - scroll * 2.2,
    );
    group.rotation.set(
      0.06 * Math.sin(c * 1.35 + 0.2) + scroll * 0.25 - (wide ? 0 : 0.1),
      yaw + Math.sin(c) * 0.42,
      -0.2 - 0.24 * Math.sin(c + 0.35),
    );

    const glide = 0.55 + 0.45 * Math.sin(t * 0.5 + 0.8);
    const flap = 0.1 + 0.2 * Math.sin(t * 2.1) * glide;
    flapSwift(this.swift, flap, 0.08 + 0.2 * Math.sin(t * 2.1 - 0.7) * glide, 0.06 * Math.sin(c));
    this.swift.tail.rotation.y = Math.sin(t * 1.05) * 0.14;
    this.swift.head.rotation.x = -0.04 + Math.sin(t * 0.8) * 0.05;

    const sheetScale = scale * 0.86;
    this.sheets.forEach((item, index) => {
      const lag = index + 1;
      const sheet = item.rig.group;
      const trailX = wide ? 0.42 + lag * 0.34 : 0.16 + lag * 0.15;
      const sheetX =
        group.position.x -
        trailX +
        Math.sin(t * 0.5 + item.phase) * (0.2 + item.spread * 0.26);
      const sheetY =
        baseY +
        ((lag % 3) - 1) * (wide ? 0.26 : 0.15) -
        lag * (wide ? 0.1 : 0.06) +
        Math.sin(t * 0.85 + item.phase * 1.6) * 0.2 +
        scrollLift;
      const sheetZ = group.position.z - 0.25 - item.depth * 0.5 + Math.cos(t * 0.45 + item.phase) * 0.42;
      sheet.position.set(sheetX, sheetY, sheetZ);
      sheet.rotation.set(
        t * 0.35 * item.spin + item.phase,
        t * 0.28 * item.spin + item.phase * 2,
        Math.sin(t * 0.6 + item.phase) * 0.55,
      );
      sheet.scale.setScalar(sheetScale);
    });
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    if (this.raf) cancelAnimationFrame(this.raf);
    this.raf = 0;
    this.resizeObserver.disconnect();
    this.intersection.disconnect();
    window.removeEventListener('pointermove', this.onPointerMove);
    document.removeEventListener('visibilitychange', this.onVisibility);
    disposeObject(this.scene);
    this.scene.clear();
    for (const item of this.sheets) {
      disposeObject(item.rig.group);
      item.rig.group.removeFromParent();
    }
    this.swift.dispose();
    this.swift.group.removeFromParent();
    this.renderer.dispose();
  }
}
