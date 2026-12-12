import { definePlugin } from "@companion-lab/plugin";
import { SettingsTab } from "./SettingsTab";

export default definePlugin((ctx) => {
  ctx.log.info("activating desktop-control plugin");

  ctx.settings.registerTab({
    id: "desktop-control",
    label: "Desktop Control",
    group: "Companion",
    order: 34,
    desc: "Mouse, keyboard, screenshots, windows, accessibility, OCR, clipboard and waits for the avatar.",
    icon: ({ className }: { className?: string }) => (
      <svg
        className={className}
        width="16"
        height="16"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
      >
        <rect x="2" y="3" width="20" height="14" rx="2" />
        <path d="M8 21h8M12 17v4" />
        <path d="M6 8h2M6 11h2M10 8h2M10 11h2" />
      </svg>
    ),
    component: function DesktopControlSettings() {
      return <SettingsTab ctx={ctx} />;
    },
  });

  // Reinforce the observe → act → verify loop for every model, including the
  // Gemini Live session (which is server-driven and has no client-side loop).
  ctx.systemPrompt.register({
    id: "desktop-control.observe-act-verify",
    order: 40,
    text: `When using desktop-control tools, work in a loop: after every action, observe the result before deciding the next step (take a screenshot or read the accessibility tree). Never repeat an identical click or key press more than twice without new evidence. Keep going until the user's goal is complete, then summarize briefly. Coordinates are screen points; element references come from get_accessibility_tree.`,
  });
});
