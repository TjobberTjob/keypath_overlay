/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        // Tooltip chrome — matches the addon's in-game look.
        "wcl-bg": "#0B0F1F",
        "wcl-border": "#7A6B43",
        "wcl-close": "#6E1A1A",
        "wcl-close2": "#2B0000",
        "wcl-band": "#131A2C",
        // Quality palette (WoW item-color convention).
        "q-grey": "#9E9E9E",
        "q-white": "#FFFFFF",
        "q-green": "#1EFF00",
        "q-blue": "#40C4FF",
        "q-purple": "#A335EE",
        "q-orange": "#FF8000",
        "q-gold": "#FFD100",
        "q-muted": "#888888",
      },
      fontFamily: {
        ui: ['"Segoe UI"', "system-ui", "sans-serif"],
        mono: ["Consolas", "monospace"],
      },
    },
  },
  plugins: [],
};
