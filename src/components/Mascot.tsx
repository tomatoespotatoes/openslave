import { useEffect, useRef } from "react";

interface MascotProps {
  /** Agent name, drawn with the white shadow over the orb. */
  name: string;
  /** True while the agent is generating — the orb gets a gentle pulse. */
  thinking: boolean;
  /** The orb itself is clickable (wakes up / blinks). */
  onPoke?: () => void;
}

/**
 * The black orb with two eyes. Eyes blink on a human-ish rhythm and dart
 * around smoothly (a little spring, so the look-around feels alive).
 * Pupils drift toward the pointer and rest slightly toward the chat below.
 */
export function Mascot({ name, thinking, onPoke }: MascotProps) {
  const orbRef = useRef<HTMLButtonElement>(null);
  const eyeL = useRef<HTMLDivElement>(null);
  const eyeR = useRef<HTMLDivElement>(null);
  const pupilL = useRef<HTMLDivElement>(null);
  const pupilR = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const orb = orbRef.current;
    const eyesRaw = [eyeL.current, eyeR.current];
    const pupilsRaw = [pupilL.current, pupilR.current];
    if (!orb || eyesRaw.some((e) => !e) || pupilsRaw.some((p) => !p)) return;
    const eyes = eyesRaw as HTMLDivElement[];
    const pupils = pupilsRaw as HTMLDivElement[];

    const MAX_X = 2.4;
    const MAX_Y = 1.9;
    let lookX = 0;
    let lookY = 0.6; // resting glance slightly down toward the chat
    let curX = lookX;
    let curY = lookY;
    let raf = 0;
    let last = performance.now();
    let nextLook = performance.now() + 1400;
    let blinkTimer = 0;
    let blinkEnd = 0;
    let doubleBlink = 0;

    const scheduleBlink = () => {
      blinkTimer = window.setTimeout(() => {
        blinkEnd = performance.now() + 170;
        if (Math.random() < 0.18) doubleBlink = 1;
        scheduleBlink();
      }, 1800 + Math.random() * 3600);
    };

    const pickLook = () => {
      const r = Math.random();
      if (r < 0.18) {
        lookX = (Math.random() - 0.5) * 0.6;
        lookY = 0.5 + Math.random() * 0.4;
      } else {
        lookX = (Math.random() * 2 - 1) * MAX_X;
        lookY = (Math.random() * 2 - 1) * MAX_Y;
      }
    };

    const tick = (now: number) => {
      const dt = Math.min(64, now - last);
      last = now;

      const k = 1 - Math.exp(-dt / 120);
      curX += (lookX - curX) * k;
      curY += (lookY - curY) * k;

      for (const p of pupils) {
        p.style.transform = `translate(${curX.toFixed(2)}px, ${curY.toFixed(2)}px)`;
      }

      let squash = 1;
      if (now < blinkEnd) {
        const t = 1 - (blinkEnd - now) / 170;
        squash = 1 - Math.sin(Math.PI * t) * 0.92;
      } else if (doubleBlink > 0 && now >= blinkEnd + 70) {
        doubleBlink = 0;
        blinkEnd = now + 150;
      }
      for (const e of eyes) {
        e.style.transform = `scaleY(${Math.max(0.06, squash).toFixed(3)})`;
      }

      if (now >= nextLook) {
        pickLook();
        nextLook = now + 900 + Math.random() * 2300;
      }

      raf = requestAnimationFrame(tick);
    };

    const onPointer = (e: PointerEvent) => {
      const rect = orb.getBoundingClientRect();
      const cx = rect.left + rect.width / 2;
      const cy = rect.top + rect.height / 2;
      const dx = e.clientX - cx;
      const dy = e.clientY - cy;
      const dist = Math.hypot(dx, dy);
      if (dist < 220 && dist > 1) {
        lookX = (dx / dist) * MAX_X * Math.min(1, dist / 60);
        lookY = (dy / dist) * MAX_Y * Math.min(1, dist / 60);
        nextLook = performance.now() + 1200;
      }
    };

    if (!reduce) {
      scheduleBlink();
      raf = requestAnimationFrame(tick);
      window.addEventListener("pointermove", onPointer, { passive: true });
    } else {
      for (const p of pupils) p.style.transform = `translate(${lookX}px, ${lookY}px)`;
    }

    return () => {
      cancelAnimationFrame(raf);
      window.clearTimeout(blinkTimer);
      window.removeEventListener("pointermove", onPointer);
    };
  }, []);

  const poke = () => {
    for (const e of [eyeL.current, eyeR.current]) {
      if (!e) continue;
      e.animate(
        [
          { transform: "scaleY(1)" },
          { transform: "scaleY(0.08)", offset: 0.45 },
          { transform: "scaleY(1)" },
        ],
        { duration: 260, easing: "ease-in-out" },
      );
    }
    onPoke?.();
  };

  return (
    <div className="mascot" data-thinking={thinking ? "true" : "false"}>
      <div className="mascot-stage">
        <button
          ref={orbRef}
          type="button"
          className="orb"
          onClick={poke}
          aria-label={`${name} — tap to blink`}
          title="Hi! I'm listening."
        >
          <div className="orb-highlight" aria-hidden="true" />
          <div className="eye eye-l" ref={eyeL}>
            <div className="pupil" ref={pupilL} />
          </div>
          <div className="eye eye-r" ref={eyeR}>
            <div className="pupil" ref={pupilR} />
          </div>
        </button>
        <span className="mascot-shadow" aria-hidden="true">{name}</span>
      </div>
    </div>
  );
}
