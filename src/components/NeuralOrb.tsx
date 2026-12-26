import { useEffect, useRef, useState } from "react";
import type { Theme } from "../lib/theme";

export type OrbMood =
  | "dormant"
  | "engaged"
  | "working"
  | "ready"
  | "alert"
  | "connecting"
  | "awaiting"
  | "streaming"
  | "listening"
  | "speaking";

interface NeuralOrbProps {
  mood: OrbMood;
  theme: Theme;
}

interface OrbPalette {
  core: string;
  mid: string;
  edge: string;
  spark: string;
  alert: string;
}

interface Particle {
  x: number;
  y: number;
  z: number;
  size: number;
  phase: number;
  warmth: number;
}

interface Ember {
  angle: number;
  radius: number;
  speed: number;
  size: number;
  phase: number;
  twinkle: number;
}

interface MoodTarget {
  speed: number;
  energy: number;
  pulse: number;
  spread: number;
}

const MOOD_TARGETS: Record<OrbMood, MoodTarget> = {
  dormant: { speed: 0.16, energy: 0.52, pulse: 0.32, spread: 0.88 },
  engaged: { speed: 0.32, energy: 0.72, pulse: 0.5, spread: 0.98 },
  working: { speed: 1.28, energy: 1.16, pulse: 1, spread: 1.12 },
  ready: { speed: 0.42, energy: 0.96, pulse: 0.68, spread: 1.03 },
  alert: { speed: 0.82, energy: 0.88, pulse: 0.9, spread: 1.06 },
  connecting: { speed: 0.72, energy: 0.86, pulse: 0.74, spread: 1 },
  awaiting: { speed: 0.54, energy: 0.9, pulse: 0.62, spread: 1.02 },
  streaming: { speed: 1.1, energy: 1.1, pulse: 0.92, spread: 1.1 },
  listening: { speed: 0.38, energy: 0.78, pulse: 0.98, spread: 0.96 },
  speaking: { speed: 1.26, energy: 1.16, pulse: 0.84, spread: 1.12 },
};

const FALLBACK_PALETTE: OrbPalette = {
  core: "#fff4dc",
  mid: "#ff5a2b",
  edge: "#a81915",
  spark: "#ffc27d",
  alert: "#ffb3a8",
};

function readPalette(canvas: HTMLCanvasElement): OrbPalette {
  const styles = getComputedStyle(canvas);
  const read = (name: string, fallback: string) => {
    const value = styles.getPropertyValue(name).trim();
    return value || fallback;
  };
  return {
    core: read("--orb-core", FALLBACK_PALETTE.core),
    mid: read("--orb-mid", FALLBACK_PALETTE.mid),
    edge: read("--orb-edge", FALLBACK_PALETTE.edge),
    spark: read("--orb-spark", FALLBACK_PALETTE.spark),
    alert: read("--orb-alert", FALLBACK_PALETTE.alert),
  };
}

function parseColor(value: string): [number, number, number] {
  const hex = value.replace("#", "").trim();
  if (/^[0-9a-fA-F]{6}$/.test(hex)) {
    return [
      parseInt(hex.slice(0, 2), 16),
      parseInt(hex.slice(2, 4), 16),
      parseInt(hex.slice(4, 6), 16),
    ];
  }
  if (/^[0-9a-fA-F]{3}$/.test(hex)) {
    return [
      parseInt(hex[0] + hex[0], 16),
      parseInt(hex[1] + hex[1], 16),
      parseInt(hex[2] + hex[2], 16),
    ];
  }
  return [255, 112, 72];
}

function rgba(value: string, alpha: number): string {
  const [red, green, blue] = parseColor(value);
  return `rgba(${red}, ${green}, ${blue}, ${Math.max(0, Math.min(1, alpha)).toFixed(3)})`;
}

function mixColor(from: string, to: string, amount: number): string {
  const a = parseColor(from);
  const b = parseColor(to);
  const t = Math.max(0, Math.min(1, amount));
  const channel = (index: number) => Math.round(a[index] + (b[index] - a[index]) * t);
  return `rgb(${channel(0)}, ${channel(1)}, ${channel(2)})`;
}

function seededRandom(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state * 1664525 + 1013904223) >>> 0;
    return state / 4294967296;
  };
}

function buildParticles(): { particles: Particle[]; links: Array<[number, number]> } {
  const random = seededRandom(4126);
  const count = 540;
  const particles: Particle[] = [];
  const goldenAngle = Math.PI * (3 - Math.sqrt(5));

  for (let index = 0; index < count; index += 1) {
    const y = 1 - (index / (count - 1)) * 2;
    const radius = Math.sqrt(Math.max(0, 1 - y * y));
    const theta = index * goldenAngle;
    particles.push({
      x: Math.cos(theta) * radius,
      y,
      z: Math.sin(theta) * radius,
      size: 0.55 + random() * 1.25,
      phase: random() * Math.PI * 2,
      warmth: random(),
    });
  }

  const links: Array<[number, number]> = [];
  const seen = new Set<string>();
  for (let index = 0; index < 190; index += 1) {
    const a = Math.floor(random() * 260);
    const b = Math.floor(random() * count);
    if (a === b) {
      continue;
    }
    const dot =
      particles[a].x * particles[b].x +
      particles[a].y * particles[b].y +
      particles[a].z * particles[b].z;
    if (dot < 0.72 || dot > 0.97) {
      continue;
    }
    const key = a < b ? `${a}:${b}` : `${b}:${a}`;
    if (seen.has(key)) {
      continue;
    }
    seen.add(key);
    links.push([a, b]);
  }

  return { particles, links };
}

function buildEmbers(): Ember[] {
  const random = seededRandom(901);
  return Array.from({ length: 26 }, () => ({
    angle: random() * Math.PI * 2,
    radius: 1.16 + random() * 0.42,
    speed: 0.12 + random() * 0.28,
    size: 0.7 + random() * 1.7,
    phase: random() * Math.PI * 2,
    twinkle: 0.7 + random() * 1.6,
  }));
}

const { particles: PARTICLES, links: LINKS } = buildParticles();
const EMBERS = buildEmbers();

function usePrefersReducedMotion(): boolean {
  const [reduced, setReduced] = useState(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
      return false;
    }
    return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  });

  useEffect(() => {
    if (typeof window.matchMedia !== "function") {
      return;
    }
    const query = window.matchMedia("(prefers-reduced-motion: reduce)");
    const onChange = () => setReduced(query.matches);
    onChange();
    query.addEventListener?.("change", onChange);
    return () => query.removeEventListener?.("change", onChange);
  }, []);

  return reduced;
}

export function NeuralOrb({ mood, theme }: NeuralOrbProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const pointerRef = useRef({ x: 0, y: 0, targetX: 0, targetY: 0 });
  const reducedMotion = usePrefersReducedMotion();

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) {
      return;
    }
    const context = canvas.getContext("2d");
    if (!context) {
      return;
    }

    const palette = readPalette(canvas);
    const target = MOOD_TARGETS[mood];
    let width = 0;
    let height = 0;
    let dpr = 1;

    const resize = () => {
      const bounds = canvas.getBoundingClientRect();
      width = Math.max(1, bounds.width || 320);
      height = Math.max(1, bounds.height || 320);
      dpr = Math.min(window.devicePixelRatio || 1, 2);
      canvas.width = Math.round(width * dpr);
      canvas.height = Math.round(height * dpr);
    };
    resize();

    const resizeObserver =
      typeof ResizeObserver === "function" ? new ResizeObserver(resize) : null;
    resizeObserver?.observe(canvas);

    const speed = target.speed;
    let energy = target.energy;
    let pulse = target.pulse;
    let spread = target.spread;

    const draw = (time: number, instant: boolean) => {
      context.setTransform(dpr, 0, 0, dpr, 0, 0);
      context.clearRect(0, 0, width, height);

      if (!instant) {
        const blend = 0.035;
        energy += (target.energy - energy) * blend;
        pulse += (target.pulse - pulse) * blend;
        spread += (target.spread - spread) * blend;
      } else {
        energy = target.energy;
        pulse = target.pulse;
        spread = target.spread;
      }

      const pointer = pointerRef.current;
      if (!instant) {
        pointer.x += (pointer.targetX - pointer.x) * 0.05;
        pointer.y += (pointer.targetY - pointer.y) * 0.05;
      } else {
        pointer.x = 0;
        pointer.y = 0;
      }

      const centerX = width / 2;
      const centerY = height / 2;
      const base = Math.min(width, height) * 0.265;
      const tilt = 0.42;
      const rotation = time * speed * 0.62 + 0.35 + pointer.x * 0.24;
      const tiltX = -0.3 + Math.sin(time * 0.22) * 0.06 - pointer.y * 0.18;
      const cosY = Math.cos(rotation);
      const sinY = Math.sin(rotation);
      const cosX = Math.cos(tiltX);
      const sinX = Math.sin(tiltX);
      const working = mood === "working" ? 1 : 0;
      const alertness = mood === "alert" ? 1 : 0;
      const accentColor = alertness ? palette.alert : palette.spark;

      // Outer heat bloom
      const bloom = context.createRadialGradient(
        centerX,
        centerY,
        base * 0.1,
        centerX,
        centerY,
        base * 2.35,
      );
      bloom.addColorStop(0, rgba(palette.mid, 0.34 * energy));
      bloom.addColorStop(0.42, rgba(palette.mid, 0.13 * energy));
      bloom.addColorStop(0.72, rgba(palette.edge, 0.05 * energy));
      bloom.addColorStop(1, rgba(palette.edge, 0));
      context.fillStyle = bloom;
      context.beginPath();
      context.arc(centerX, centerY, base * 2.35, 0, Math.PI * 2);
      context.fill();

      // Instrument rings
      context.save();
      context.translate(centerX, centerY);
      for (let ring = 0; ring < 3; ring += 1) {
        const ringTilt = tilt + ring * 0.95 + rotation * (ring % 2 === 0 ? 0.08 : -0.06);
        const ringRadius = base * (1.42 + ring * 0.13);
        context.save();
        context.rotate(ringTilt);
        context.strokeStyle = rgba(
          ring === 1 ? accentColor : palette.spark,
          (0.13 + energy * 0.11) * (ring === 1 ? 0.85 : 1),
        );
        context.lineWidth = ring === 1 ? 1.15 : 0.8;
        context.setLineDash(ring === 0 ? [2, 9] : ring === 2 ? [36, 16] : []);
        context.beginPath();
        context.ellipse(0, 0, ringRadius, ringRadius * (0.34 + ring * 0.05), 0, 0, Math.PI * 2);
        context.stroke();
        context.restore();
      }
      context.restore();

      // Project particles
      const projected = new Array<{ x: number; y: number; z: number }>(PARTICLES.length);
      const sphereRadius = base * spread * (1 + Math.sin(time * 0.9) * 0.012 * pulse);

      for (let index = 0; index < PARTICLES.length; index += 1) {
        const particle = PARTICLES[index];
        const breathe = 1 + Math.sin(time * (0.6 + pulse * 1.5) + particle.phase) * 0.018;
        const x1 = particle.x * cosY - particle.z * sinY;
        const z1 = particle.x * sinY + particle.z * cosY;
        const y2 = particle.y * cosX - z1 * sinX;
        const z2 = particle.y * sinX + z1 * cosX;
        const perspective = 2.9 / (2.9 - z2);
        projected[index] = {
          x: centerX + x1 * sphereRadius * perspective * breathe,
          y: centerY + y2 * sphereRadius * perspective * breathe,
          z: z2,
        };
      }

      // Neural filaments
      context.lineCap = "round";
      for (const [a, b] of LINKS) {
        const first = projected[a];
        const second = projected[b];
        const depth = (first.z + second.z) / 2;
        if (depth < -0.35) {
          continue;
        }
        context.strokeStyle = rgba(
          palette.spark,
          Math.max(0, (depth + 0.35) / 1.35) * (0.12 + energy * 0.17),
        );
        context.lineWidth = 0.7;
        context.beginPath();
        context.moveTo(first.x, first.y);
        context.lineTo(second.x, second.y);
        context.stroke();
      }

      // Particle shell, back to front
      const order = Array.from(PARTICLES.keys()).sort(
        (left, right) => projected[left].z - projected[right].z,
      );
      for (const index of order) {
        const particle = PARTICLES[index];
        const point = projected[index];
        const depth = (point.z + 1) / 2;
        const flicker = 0.78 + 0.22 * Math.sin(time * (1.1 + pulse * 1.8) + particle.phase);
        const alpha = (0.1 + depth * 0.74) * flicker * (0.72 + energy * 0.3);
        const radius = particle.size * (0.55 + depth * 0.75) * (0.88 + energy * 0.2);
        const color =
          particle.warmth > 0.76
            ? mixColor(palette.spark, palette.core, depth * 0.7)
            : mixColor(palette.mid, palette.spark, particle.warmth * 0.82);
        context.fillStyle = rgba(color, alpha);
        if (depth > 0.74) {
          context.beginPath();
          context.arc(point.x, point.y, radius * 2.6, 0, Math.PI * 2);
          context.fillStyle = rgba(accentColor, alpha * 0.14);
          context.fill();
        }
        context.beginPath();
        context.arc(point.x, point.y, radius, 0, Math.PI * 2);
        context.fill();
      }

      // Molten core
      const corePulse =
        1 + Math.sin(time * (1.1 + pulse * 2.1)) * 0.055 * (0.5 + pulse) + working * 0.07;
      const coreRadius = base * 0.46 * corePulse;
      const core = context.createRadialGradient(
        centerX - base * 0.07,
        centerY - base * 0.08,
        base * 0.02,
        centerX,
        centerY,
        coreRadius,
      );
      core.addColorStop(0, rgba(palette.core, 0.96));
      core.addColorStop(0.24, rgba(palette.spark, 0.84));
      core.addColorStop(0.58, rgba(palette.mid, 0.46));
      core.addColorStop(1, rgba(palette.edge, 0));
      context.fillStyle = core;
      context.beginPath();
      context.arc(centerX, centerY, coreRadius, 0, Math.PI * 2);
      context.fill();

      // Arc flare
      if (energy > 0.6) {
        context.save();
        context.translate(centerX, centerY);
        context.rotate(rotation * 0.8);
        context.strokeStyle = rgba(accentColor, Math.min(0.85, (energy - 0.52) * 0.85));
        context.lineWidth = 1.6;
        context.lineCap = "round";
        context.beginPath();
        context.arc(0, 0, base * 1.07, -0.75, -0.12);
        context.stroke();
        context.beginPath();
        context.arc(0, 0, base * 1.07, Math.PI - 0.55, Math.PI - 0.1);
        context.stroke();
        context.restore();
      }

      // Orbiting embers
      for (const ember of EMBERS) {
        const angle = ember.angle + time * ember.speed * (0.35 + energy * 0.55);
        const orbit = base * ember.radius * (1 + Math.sin(time * 0.6 + ember.phase) * 0.025);
        const x = centerX + Math.cos(angle) * orbit;
        const y = centerY + Math.sin(angle) * orbit * 0.78;
        const twinkle = 0.5 + 0.5 * Math.sin(time * ember.twinkle + ember.phase);
        context.fillStyle = rgba(accentColor, (0.14 + energy * 0.45) * (0.35 + twinkle * 0.65));
        context.beginPath();
        context.arc(x, y, ember.size * (0.7 + twinkle * 0.4), 0, Math.PI * 2);
        context.fill();
      }
    };

    if (reducedMotion) {
      draw(0.85, true);
      return () => {
        resizeObserver?.disconnect();
      };
    }

    let frame = 0;
    let start = 0;
    let previous = 0;
    const loop = (now: number) => {
      if (!start) {
        start = now;
        previous = now;
      }
      const elapsed = (now - start) / 1000;
      const delta = Math.min(0.05, (now - previous) / 1000);
      previous = now;
      const pointer = pointerRef.current;
      pointer.x += (pointer.targetX - pointer.x) * Math.min(1, delta * 7);
      pointer.y += (pointer.targetY - pointer.y) * Math.min(1, delta * 7);
      draw(elapsed, false);
      frame = window.requestAnimationFrame(loop);
    };
    frame = window.requestAnimationFrame(loop);

    return () => {
      window.cancelAnimationFrame(frame);
      resizeObserver?.disconnect();
    };
  }, [mood, theme, reducedMotion]);

  const label =
    mood === "working"
      ? "Ultron neural orb spinning up while the local bridge works"
      : mood === "connecting"
        ? "Ultron neural orb reaching the configured model provider"
        : mood === "awaiting"
          ? "Ultron neural orb waiting for the model to answer"
          : mood === "streaming"
            ? "Ultron neural orb streaming the reply"
            : mood === "listening"
              ? "Ultron neural orb listening to the microphone"
              : mood === "speaking"
                ? "Ultron neural orb speaking the reply aloud"
                : mood === "alert"
        ? "Ultron neural orb in an alert glow"
        : mood === "ready"
          ? "Ultron neural orb glowing in a locked, settled state"
          : mood === "engaged"
            ? "Ultron neural orb awake and listening for commands"
            : "Ultron neural orb resting in ember light";

  return (
    <div
      className="orb"
      role="img"
      aria-label={label}
      onPointerMove={(event) => {
        if (reducedMotion) {
          return;
        }
        const bounds = event.currentTarget.getBoundingClientRect();
        if (!bounds.width || !bounds.height) {
          return;
        }
        pointerRef.current.targetX = ((event.clientX - bounds.left) / bounds.width - 0.5) * 2;
        pointerRef.current.targetY = ((event.clientY - bounds.top) / bounds.height - 0.5) * 2;
      }}
      onPointerLeave={() => {
        pointerRef.current.targetX = 0;
        pointerRef.current.targetY = 0;
      }}
    >
      <canvas ref={canvasRef} aria-hidden="true" />
    </div>
  );
}
