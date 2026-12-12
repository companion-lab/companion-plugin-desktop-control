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
});
