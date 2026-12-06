/** Lalia's mascot: a speech bubble with a smile and a hand up. */
const LaliaMascot = ({ className = "" }: { className?: string }) => (
  <svg
    viewBox="0 0 151 165"
    className={className}
    fill="none"
    strokeLinecap="round"
    strokeLinejoin="round"
    xmlns="http://www.w3.org/2000/svg"
    aria-hidden="true"
  >
    <path
      className="stroke-logo-primary"
      strokeWidth="19"
      d="M117 104C131 93 136 74 133 54"
    />
    <circle className="fill-logo-primary" cx="132" cy="45" r="16" />
    <path
      className="fill-logo-primary"
      d="M69 24C106 24 130 49 130 86C130 123 106 147 69 147H62L30 163C25 165 21 161 22 156L26 137C14 125 8 107 8 86C8 49 32 24 69 24Z"
    />
    <g className="fill-mascot-line">
      <ellipse cx="50" cy="72" rx="7" ry="9" />
      <ellipse cx="88" cy="72" rx="7" ry="9" />
    </g>
    <path
      className="stroke-mascot-line"
      strokeWidth="7"
      d="M47 98C54 115 84 115 91 98"
    />
  </svg>
);

export default LaliaMascot;
