interface MascotProps {
  /** True while the agent is generating. The ball stays still; kept for API compatibility. */
  thinking?: boolean;
  /** Accessible label for the ball. */
  label?: string;
}

/**
 * A flat black (light theme) or white (dark theme) circle with two eyes.
 * The eyes are a single flat color. Nothing moves: the circle never changes
 * size and the eyes never blink.
 */
export function Mascot({ label = "OpenSlave" }: MascotProps) {
  return (
    <div className="mascot">
      <div className="ball" role="img" aria-label={label}>
        <span className="eye eye-l" aria-hidden="true" />
        <span className="eye eye-r" aria-hidden="true" />
      </div>
    </div>
  );
}
