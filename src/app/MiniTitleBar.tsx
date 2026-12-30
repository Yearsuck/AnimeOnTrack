import { isMobile } from "../lib/platform";
import { WindowControls } from "../views/WindowControls";

// Frameless window: every screen needs *some* draggable strip with the
// window controls, or the loading/onboarding views (which don't render the
// main topbar) would leave the user unable to move or close the window.
export const MiniTitleBar = () => isMobile ? null : (
  <div className="titlebar-min" data-tauri-drag-region>
    <WindowControls />
  </div>
);
