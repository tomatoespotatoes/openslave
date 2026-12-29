import { useEffect, useRef } from "react";

interface MascotProps {
  /** True while the agent is generating. The eyes blink a little more. */
  thinking: boolean;
  /** The ball itself is clickable (wakes up / blinks). */
  onPoke?: () => void;
  /** Accessible label for the ball button. */
  label?: string;
}

/**
 * A flat black (light theme) or white (dark theme) circle with two eyes.
 * The eyes are a single flat color and blink on a human-ish rhythm. There are
 * no highlights, shadows or glows anywhere: everything here is flat.
 */
export function Mascot({ thinking, onPoke, label = "Tap to blink" }: MascotProps) {
  const ballRef = useRef<HTMLButtonElement>(null);
  const eyeL = useRef<HTMLDivElement>(null);
  const eyeR = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const ball = ballRef.current;
    const eyesRaw = [eyeL.current, eyeR.current];
    if (!ball || eyesRaw.some((e) => !e)) return;
    const eyes = eyesRaw as HTMLDivElement[];

    let raf = 0;
    let last = performance.now();
    let blinkEnd = 0;
    let blinkTimer = 0;
    let doubleBlink = 0;

    const scheduleBlink = () => {
      blinkTimer = window.setTimeout(() => {
        blinkEnd = performance.now() + 170;
        if (Math.random() < 0.18) doubleBlink = 1;
        scheduleBlink();
      }, 1800 + Math.random() * 3600);
    };

    const tick = (now: number) => {
      const dt = Math.min(64, now - last);
      last = now;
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
      void dt;
      raf = requestAnimationFrame(tick);
    };

    if (!reduce) {
      scheduleBlink();
      raf = requestAnimationFrame(tick);
    }

    return () => {
      cancelAnimationFrame(raf);
      window.clearTimeout(blinkTimer);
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
      <button
        ref={ballRef}
        type="button"
        className="ball"
        onClick={poke}
        aria-label={label}
        title="Hi, I'm listening."
      >
        <span className="eye eye-l" ref={eyeL} aria-hidden="true" />
        <span className="eye eye-r" ref={eyeR} aria-hidden="true" />
      </button>
    </div>
  );
}
