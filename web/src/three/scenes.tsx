import { useEffect, useRef } from 'react';
import { HeroScene, type HeroVariant } from './HeroScene';
import { JourneyScene } from './JourneyScene';
import { usePrefersReducedMotion } from '../lib/motion';

interface HeroCanvasProps {
  variant?: HeroVariant;
  className?: string;
}

/**
 * Full-bleed transparent canvas for the free-flight swift. It fills its
 * positioned parent; the parent owns the layout. No controls, no frame.
 */
export function HeroCanvas({ variant = 'hero', className = '' }: HeroCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const reduced = usePrefersReducedMotion();

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    let scene: HeroScene | null = null;
    try {
      scene = new HeroScene(canvas, { variant, reducedMotion: reduced });
      scene.start();
    } catch {
      scene = null;
    }
    return () => {
      scene?.dispose();
    };
  }, [variant, reduced]);

  return <canvas ref={canvasRef} className={`scene-canvas ${className}`.trim()} aria-hidden="true" />;
}

interface JourneyCanvasProps {
  /** Progress through the four beats, 0 to 1. */
  progress: number;
  /** Run the idle motion loop (swift bob, wing flap). Off for stills. */
  active?: boolean;
  className?: string;
}

/**
 * Canvas for the pinned scroll film. With `active` false it draws a single
 * still at `progress` — used on phones and with reduced motion.
 */
export function JourneyCanvas({ progress, active = true, className = '' }: JourneyCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const sceneRef = useRef<JourneyScene | null>(null);
  const progressRef = useRef(progress);
  const activeRef = useRef(active);
  const reduced = usePrefersReducedMotion();

  progressRef.current = progress;
  activeRef.current = active;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    let scene: JourneyScene | null = null;
    try {
      scene = new JourneyScene(canvas, { reducedMotion: reduced });
      sceneRef.current = scene;
      scene.setProgress(progressRef.current, 0);
      if (activeRef.current && !reduced) scene.start();
      else scene.renderOnce(progressRef.current);
    } catch {
      scene = null;
    }
    return () => {
      sceneRef.current = null;
      scene?.dispose();
    };
  }, [reduced]);

  useEffect(() => {
    const scene = sceneRef.current;
    if (!scene) return;
    if (active && !reduced) {
      scene.setProgress(progress);
      scene.start();
    } else {
      scene.stop();
      scene.setProgress(progress, 0);
      scene.renderOnce(progress);
    }
  }, [progress, active, reduced]);

  return <canvas ref={canvasRef} className={`scene-canvas ${className}`.trim()} aria-hidden="true" />;
}
