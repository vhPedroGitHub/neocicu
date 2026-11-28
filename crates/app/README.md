# Neocicu desktop shell

Run `cargo run -p neocicu-app --bin neocicu` from the repository root on a
desktop session with a working wgpu graphics driver. This is the first window
only: it does not open projects or edit circuits.

- Drag tabs within the window to dock or group them. Drag a divider to resize
  the adjacent panels. The layout is restored the next time you open Neocicu;
  **View → Reset Layout** restores the defaults.
- **View → Theme** offers System, Light, and Dark. **View → Display Units**
  sets the unit label in the status bar; it does not convert project data.
  The window follows the display's native scale; **View → UI Zoom** adjusts
  the interface size independently.
- Press **Tab** or **Shift+Tab** to move focus, **Enter** or **Space** to
  activate a control, and the **arrow keys** to resize a focused divider.
  **F1** opens the shortcut list. Reopening panels and resetting the layout
  work with the keyboard; dragging tabs into a custom layout requires a pointer.
