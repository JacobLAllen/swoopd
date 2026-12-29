import * as THREE from 'three';

/* ------------------------------------------------------------- helpers -- */

export const clamp01 = (value: number): number => Math.min(1, Math.max(0, value));
export const lerp = (a: number, b: number, t: number): number => a + (b - a) * t;

/** 0 to 1 between a and b, eased in and out. */
export function range(value: number, a: number, b: number): number {
  if (a === b) return value < a ? 0 : 1;
  return clamp01((value - a) / (b - a));
}

export function smooth(t: number): number {
  const v = clamp01(t);
  return v * v * (3 - 2 * v);
}

export function easeOut(t: number): number {
  const v = clamp01(t);
  return 1 - Math.pow(1 - v, 3);
}

export function easeInOut(t: number): number {
  const v = clamp01(t);
  return v < 0.5 ? 4 * v * v * v : 1 - Math.pow(-2 * v + 2, 3) / 2;
}

/** Seeded pseudo-random generator (mulberry32). */
export function seeded(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/* -------------------------------------------------------------- palette -- */

export const COLOR = {
  carbon: 0x0b0c0f,
  bone: 0xf4f0e7,
  paper: 0xeee5d3,
  paperShade: 0xe0d5c0,
  ember: 0xff6a35,
  emberDeep: 0xc8451c,
  ink: 0x1a0c06,
  steel: 0x262a33,
  steelLight: 0x8a8f9c,
  warmGrey: 0x8d8880,
} as const;

type Tri = [number, number, number][];

export function paperMaterial(
  color: number,
  options: {
    roughness?: number;
    metalness?: number;
    side?: THREE.Side;
    emissive?: number;
    emissiveIntensity?: number;
    flat?: boolean;
  } = {},
): THREE.MeshStandardMaterial {
  return new THREE.MeshStandardMaterial({
    color,
    roughness: options.roughness ?? 0.82,
    metalness: options.metalness ?? 0.02,
    flatShading: options.flat ?? true,
    side: options.side ?? THREE.DoubleSide,
    emissive: options.emissive ?? 0x000000,
    emissiveIntensity: options.emissiveIntensity ?? 0,
  });
}

function facetedGeometry(triangles: Tri[]): THREE.BufferGeometry {
  const positions: number[] = [];
  for (const triangle of triangles) {
    for (const point of triangle) positions.push(point[0], point[1], point[2]);
  }
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
  geometry.computeVertexNormals();
  return geometry;
}

export function disposeObject(root: THREE.Object3D): void {
  root.traverse((node) => {
    const mesh = node as THREE.Mesh;
    if (mesh.geometry) mesh.geometry.dispose();
    const material = mesh.material as THREE.Material | THREE.Material[] | undefined;
    if (Array.isArray(material)) material.forEach((item) => item.dispose());
    else if (material) material.dispose();
  });
}

/* ---------------------------------------------------------------- swift -- */

export interface SwiftRig {
  group: THREE.Group;
  wingL: THREE.Group;
  wingR: THREE.Group;
  tipL: THREE.Group;
  tipR: THREE.Group;
  tail: THREE.Group;
  head: THREE.Group;
  dispose: () => void;
}

/**
 * A swift folded from paper: an angular body, a small head with an ember beak,
 * forked tail, and two long swept wings with a jointed outer panel.
 * Local axes: forward +Z, up +Y, wings along X.
 */
export function buildSwift(): SwiftRig {
  const group = new THREE.Group();
  const bone = paperMaterial(COLOR.bone, { roughness: 0.84 });
  const shade = paperMaterial(COLOR.paperShade, { roughness: 0.86 });
  const innerWing = paperMaterial(COLOR.paper, { roughness: 0.84 });
  const ember = paperMaterial(COLOR.ember, { roughness: 0.72 });
  const ink = paperMaterial(COLOR.ink, { roughness: 0.6 });

  /* Body: a faceted hull with a spine and a keel. */
  const topTris: Tri[] = [];
  const bottomTris: Tri[] = [];
  for (const side of [1, -1]) {
    const headTop: [number, number, number] = [0, 0.3, 0.72];
    const headBot: [number, number, number] = [0, 0.02, 0.76];
    const back: [number, number, number] = [0, 0.32, 0.02];
    const keel: [number, number, number] = [0, -0.3, 0.2];
    const rumpTop: [number, number, number] = [0, 0.15, -0.84];
    const rumpBot: [number, number, number] = [0, -0.02, -0.78];
    const hip: [number, number, number] = [side * 0.2, 0.05, 0.06];
    topTris.push([headTop, back, hip], [back, rumpTop, hip], [hip, rumpTop, rumpBot]);
    bottomTris.push([headBot, hip, keel], [keel, hip, rumpBot], [headTop, headBot, hip]);
  }
  const topMesh = new THREE.Mesh(facetedGeometry(topTris), bone);
  const bottomMesh = new THREE.Mesh(facetedGeometry(bottomTris), shade);
  topMesh.castShadow = true;
  bottomMesh.castShadow = true;
  group.add(topMesh, bottomMesh);

  /* Head: a small folded diamond with a four-sided beak. */
  const head = new THREE.Group();
  head.position.set(0, 0.24, 0.86);
  const hTop: [number, number, number] = [0, 0.14, 0.0];
  const hBot: [number, number, number] = [0, -0.1, 0.02];
  const hFront: [number, number, number] = [0, 0.02, 0.26];
  const hBack: [number, number, number] = [0, 0.0, -0.2];
  const hLeft: [number, number, number] = [-0.1, 0.01, 0.02];
  const hRight: [number, number, number] = [0.1, 0.01, 0.02];
  const headMesh = new THREE.Mesh(
    facetedGeometry([
      [hTop, hFront, hLeft],
      [hTop, hRight, hFront],
      [hTop, hLeft, hBack],
      [hTop, hBack, hRight],
      [hBot, hLeft, hFront],
      [hBot, hFront, hRight],
      [hBot, hBack, hLeft],
      [hBot, hRight, hBack],
    ]),
    bone,
  );
  headMesh.castShadow = true;
  const beak = new THREE.Mesh(new THREE.ConeGeometry(0.036, 0.26, 4), ember);
  beak.rotation.x = Math.PI / 2;
  beak.position.set(0, 0.02, 0.37);
  beak.castShadow = true;
  head.add(headMesh, beak);
  group.add(head);

  /* Tail: two swept blades with a notch. */
  const tail = new THREE.Group();
  tail.position.set(0, 0.08, -0.8);
  const tailTris: Tri[] = [];
  for (const side of [1, -1]) {
    const v = (x: number, y: number, z: number): [number, number, number] => [x * side, y, z];
    tailTris.push(
      [v(0.02, 0, 0.04), v(0.1, 0.02, -0.42), v(0.28, 0.1, -0.98)],
      [v(0.02, 0, 0.04), v(0.28, 0.1, -0.98), v(0, 0.02, -0.52)],
    );
  }
  const tailMesh = new THREE.Mesh(facetedGeometry(tailTris), ember);
  tailMesh.castShadow = true;
  tail.add(tailMesh);
  group.add(tail);

  /* Wings: a fixed inner panel and a jointed ember outer panel. */
  const buildWing = (side: 1 | -1) => {
    const wing = new THREE.Group();
    wing.position.set(side * 0.13, 0.17, 0.16);
    wing.rotation.y = side * 0.1;
    const v = (x: number, y: number, z: number): [number, number, number] => [x * side, y, z];
    const innerGeo = facetedGeometry([
      [v(0.02, 0.02, 0.3), v(0.62, 0.1, 0.46), v(0.7, 0.04, 0.02)],
      [v(0.02, 0.02, 0.3), v(0.7, 0.04, 0.02), v(0.04, 0, -0.46)],
    ]);
    const inner = new THREE.Mesh(innerGeo, innerWing);
    inner.castShadow = true;
    wing.add(inner);

    const tip = new THREE.Group();
    tip.position.set(side * 0.66, 0.07, 0.24);
    const tipGeo = facetedGeometry([
      [v(0, 0.03, 0.22), v(0.58, 0, 0.04), v(1.52, -0.05, -0.98)],
      [v(0, 0.03, 0.22), v(1.52, -0.05, -0.98), v(0.04, -0.04, -0.22)],
    ]);
    const outer = new THREE.Mesh(tipGeo, ember);
    outer.castShadow = true;
    tip.add(outer);
    wing.add(tip);
    group.add(wing);
    return { wing, tip };
  };

  const right = buildWing(1);
  const left = buildWing(-1);

  /* Keep the ink material in use for future detail: a tiny crest fold. */
  const crest = new THREE.Mesh(
    facetedGeometry([
      [
        [0, 0.3, 0.42],
        [0, 0.36, 0.14],
        [0, 0.32, 0.02],
      ],
    ]),
    ink,
  );
  crest.castShadow = false;
  group.add(crest);

  return {
    group,
    wingL: left.wing,
    wingR: right.wing,
    tipL: left.tip,
    tipR: right.tip,
    tail,
    head,
    dispose: () => disposeObject(group),
  };
}

/** Flap the wings. `flap` is radians at the shoulder. */
export function flapSwift(rig: SwiftRig, flap: number, flex = 0.0, sweep = 0.0): void {
  rig.wingR.rotation.z = flap;
  rig.wingL.rotation.z = -flap;
  rig.tipR.rotation.z = flex;
  rig.tipL.rotation.z = -flex;
  rig.wingR.rotation.y = 0.1 - sweep;
  rig.wingL.rotation.y = -0.1 + sweep;
}

/* --------------------------------------------------------------- sheets -- */

export interface SheetRig {
  group: THREE.Group;
  dispose: () => void;
}

/** A sheet of paper with a coloured header strip, two text lines and a dog-ear. */
export function buildSheet(headerColor: number, width = 0.42, height = 0.56): SheetRig {
  const group = new THREE.Group();
  const paper = paperMaterial(COLOR.bone, { roughness: 0.88 });
  const body = new THREE.Mesh(new THREE.BoxGeometry(width, height, 0.014), paper);
  body.castShadow = true;
  group.add(body);

  const strip = new THREE.Mesh(
    new THREE.BoxGeometry(width * 0.98, height * 0.16, 0.022),
    paperMaterial(headerColor, { roughness: 0.72 }),
  );
  strip.position.set(0, height / 2 - height * 0.13, 0);
  strip.castShadow = true;
  group.add(strip);

  const lineMaterial = paperMaterial(COLOR.warmGrey, { roughness: 0.92 });
  for (let index = 0; index < 2; index += 1) {
    const lineWidth = width * (index === 0 ? 0.6 : 0.4);
    const line = new THREE.Mesh(new THREE.BoxGeometry(lineWidth, 0.024, 0.006), lineMaterial);
    line.position.set(-width / 2 + lineWidth / 2 + width * 0.09, height * 0.05 - index * height * 0.16, 0.011);
    group.add(line);
  }

  const dogEar = new THREE.Mesh(
    facetedGeometry([
      [
        [width / 2 - 0.13, -height / 2, 0.014],
        [width / 2, -height / 2 + 0.13, 0.014],
        [width / 2, -height / 2, 0.014],
      ],
    ]),
    paperMaterial(COLOR.paperShade, { roughness: 0.9 }),
  );
  group.add(dogEar);

  return { group, dispose: () => disposeObject(group) };
}

/* -------------------------------------------------------------- padlock -- */

export interface PadlockRig {
  group: THREE.Group;
  shackle: THREE.Group;
  dispose: () => void;
}

function roundedRectShape(width: number, height: number, radius: number): THREE.Shape {
  const shape = new THREE.Shape();
  const x = -width / 2;
  const y = -height / 2;
  shape.moveTo(x + radius, y);
  shape.lineTo(x + width - radius, y);
  shape.quadraticCurveTo(x + width, y, x + width, y + radius);
  shape.lineTo(x + width, y + height - radius);
  shape.quadraticCurveTo(x + width, y + height, x + width - radius, y + height);
  shape.lineTo(x + radius, y + height);
  shape.quadraticCurveTo(x, y + height, x, y + height - radius);
  shape.lineTo(x, y + radius);
  shape.quadraticCurveTo(x, y, x + radius, y);
  return shape;
}

export function buildPadlock(): PadlockRig {
  const group = new THREE.Group();

  const bodyGeo = new THREE.ExtrudeGeometry(roundedRectShape(0.5, 0.42, 0.1), {
    depth: 0.13,
    bevelEnabled: true,
    bevelThickness: 0.035,
    bevelSize: 0.03,
    bevelSegments: 3,
    curveSegments: 10,
  });
  bodyGeo.center();
  const body = new THREE.Mesh(
    bodyGeo,
    new THREE.MeshStandardMaterial({
      color: COLOR.ember,
      roughness: 0.34,
      metalness: 0.35,
      emissive: 0x3a1004,
      emissiveIntensity: 0.35,
    }),
  );
  body.castShadow = true;
  group.add(body);

  const holeMaterial = new THREE.MeshStandardMaterial({ color: 0x120a07, roughness: 0.7, metalness: 0.1 });
  const holeCircle = new THREE.Mesh(new THREE.CircleGeometry(0.05, 20), holeMaterial);
  holeCircle.position.set(0, 0.02, 0.101);
  const holeSlot = new THREE.Mesh(new THREE.PlaneGeometry(0.045, 0.1), holeMaterial);
  holeSlot.position.set(0, -0.035, 0.101);
  group.add(holeCircle, holeSlot);

  const shackle = new THREE.Group();
  const shackleMaterial = new THREE.MeshStandardMaterial({
    color: COLOR.steelLight,
    roughness: 0.28,
    metalness: 0.65,
  });
  const arc = new THREE.Mesh(new THREE.TorusGeometry(0.15, 0.042, 12, 32, Math.PI), shackleMaterial);
  arc.position.y = 0.2;
  arc.castShadow = true;
  const legLeft = new THREE.Mesh(new THREE.CylinderGeometry(0.042, 0.042, 0.12, 12), shackleMaterial);
  legLeft.position.set(-0.15, 0.15, 0);
  const legRight = legLeft.clone();
  legRight.position.x = 0.15;
  shackle.add(arc, legLeft, legRight);
  group.add(shackle);

  return { group, shackle, dispose: () => disposeObject(group) };
}
