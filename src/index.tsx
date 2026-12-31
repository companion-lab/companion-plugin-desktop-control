import { definePlugin } from "@companion-lab/plugin";
import { OcrTestTab } from "./OcrTestTab";
import { SettingsTab } from "./SettingsTab";

// True only when the host runs under the Vite dev server (`tauri dev`).
// Older hosts don't expose the flag; missing counts as production.
function isDevelopmentMode(): boolean {
  const host = globalThis as { __companion_host__?: { dev?: boolean } };
  return host.__companion_host__?.dev === true;
}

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

  if (isDevelopmentMode()) {
    ctx.settings.registerTab({
      id: "desktop-control-ocr",
      label: "OCR Test",
      group: "Companion",
      order: 35,
      desc: "Upload an image, inspect OCR bounding boxes, and move the cursor to a match.",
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
          <path d="M4 7V5a1 1 0 0 1 1-1h2M17 4h2a1 1 0 0 1 1 1v2M20 17v2a1 1 0 0 1-1 1h-2M7 20H5a1 1 0 0 1-1-1v-2" />
          <path d="M8 9h5M8 12h8M8 15h6" />
        </svg>
      ),
      component: function OcrTestSettings() {
        return <OcrTestTab ctx={ctx} />;
      },
    });
  }

  // Reinforce the observe → act → verify loop for every model, including the
  // Gemini Live session (which is server-driven and has no client-side loop).
  ctx.systemPrompt.register({
    id: "desktop-control.observe-act-verify",
    order: 40,
    text: `When using desktop-control tools, work in a loop: after every action, observe the result before deciding the next step (take a screenshot or read the accessibility tree). Never repeat an identical click or key press more than twice without new evidence. Keep going until the user's goal is complete, then summarize briefly. Coordinates are screen points; element references come from get_accessibility_tree. Vision mode: if screenshot images are delivered to you, inspect them directly and use mouse_move/mouse_click with nx/ny; call screenshot with include_text=false to skip local OCR. Local OCR/find_text is the fallback when images are omitted or for exact text lookup. In OCR/text-only mode, pass only the visible target label to find_text and mouse tools—not the user's full sentence. Example: for "Click Connect on Cloudflare", call find_text with query "Connect", inspect the matches, and click the exact Connect match (or set click=true when it is unambiguous). If image content is omitted because the model is text-only, rely on find_text OCR, list_windows, focus_window, and accessibility tools instead of screenshot images. If OCR finds no text for an icon-only control such as Play/Pause, do not repeat the same query; use get_accessibility_tree/click_element when available or a screenshot/grid coordinate click.`,
  });
});
