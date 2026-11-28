# Neocicu desktop shell

Run `cargo run -p neocicu-app --bin neocicu` from the repository root on a
desktop session with a working wgpu graphics driver. This is the first window
only: it does not open projects or edit circuits.

- Drag tabs within the window to dock or group them, or use **Organize Panels**
  from the toolbar. The layout is restored the next time you open Neocicu;
  **View → Reset Layout** restores the defaults.
- **View → Theme** offers System, Light, and Dark. **View → Display Units**
  sets the unit label in the status bar; it does not convert project data.
  The window follows the display's native scale; **View → UI Zoom** adjusts
  the interface size independently.
- Press **Tab** or **Shift+Tab** to move focus, **Enter** or **Space** to
  activate a control, and the **arrow keys** to resize a focused divider (or drag
  the divider). **F1** opens the shortcut list.
- Open **Organize Panels** with **Ctrl+5** (**Cmd+5** on macOS), or Tab to its
  toolbar button and activate it. Focus starts on the source panel choice. Pick
  a source to activate or close it (Workspace cannot be closed). To move it,
  also pick an open destination panel, then group before/after its tab or split
  to its left, right, above or below. Before/after also reorders tabs in an
  existing group. **Escape** or **Cancel panel organization** discards the
  selection without changing the layout. Focus returns to the toolbar button
  when the dialog closes.

## Desktop verification

Run the checks below in a graphical login session, not a headless build job.
For a clean baseline use a disposable profile or reset the layout with
**Ctrl+9** (**Cmd+9** on macOS) if it is safe to replace the saved layout. The
eframe data file is `neocicu/app.ron` below `$XDG_DATA_HOME` (normally
`~/.local/share`) on Linux, `~/Library/Application Support/neocicu/app.ron` on
macOS, or `%APPDATA%\neocicu\data\app.ron` on Windows.

### Window, keyboard and persistence (each platform)

1. Run `cargo run --locked -p neocicu-app --bin neocicu` from the repository root.
   Verify that a window titled **Neocicu** appears with Project, Workspace,
   Inspector and Activity visible and accepts keyboard input.
2. Tab to **Organize Panels** and press Enter. Check visible focus on a source
   choice. Use Tab and Shift+Tab, then Space to choose **Source: Activity** and
   **Destination: Workspace**. Press Escape; verify the layout is unchanged and
   focus is back on **Organize Panels**.
3. Reopen with Ctrl/Cmd+5 and select the same source and destination. Activate
   **Group after destination tab**. Check that Activity is selected in the same
   tab bar immediately after Workspace. Press Ctrl/Cmd+2 and verify that
   Workspace becomes active without moving either tab. To check splitting too,
   select Activity and Workspace again and try **Move below destination**. Tab
   to the divider between those panes and press Up/Down; check that the panes
   resize in opposite directions.
4. Leave a non-default arrangement in place. Quit normally with **Ctrl+Q** or
   **Cmd+Q** and run the same command again. Verify the arrangement, tab order
   and active tab(s) were restored but the organizer is closed. Reset to defaults
   and repeat only if the profile's initial layout can be overwritten.

### Screen-reader smoke test

eframe 0.37 is built with `accesskit`; the native wgpu integration initializes
the egui-winit adapter (AT-SPI on Linux, UI Automation on Windows, and macOS
Accessibility on macOS). The organizer uses a named dialog and egui's native
button and radio roles. Dock tabs and divider semantics are supplied by
egui_dock. Exposing an accessibility tree does not establish what a given
reader announces or whether all of its commands work.

On each platform, start the reader before launching Neocicu. Repeat the keyboard
checks with the reader enabled. Listen for the dialog name, source/destination
names and selection state, the grouping button, and the focused toolbar button
after Escape. Try activating a choice and the grouping button using the
reader's activate command, not only a raw keypress. Verify that the resulting
active tab can be discovered and that dialog controls are gone after dismissal.
Record OS/version, reader/version, what was actually announced, and any failure.

- **Linux:** In a graphical session with AT-SPI, start the GNOME Orca screen
  reader (not the Orca IDE CLI). Under GNOME the toggle is usually
  **Super+Alt+S**. With Neocicu focused, Tab to a control and check that Orca
  announces it. In flat review, try Orca's **left-click current item** command
  (**numpad Divide** in the desktop layout or **Orca+7** in the laptop layout).
- **Windows:** Start Narrator with **Win+Ctrl+Enter**. With Neocicu focused, use
  **Narrator+Space** to disable scan mode if it consumes keys; try **Narrator+Enter**
  to invoke the current control. Window launch, persistence and Narrator are
  **pending** on a Windows desktop.
- **macOS:** Turn on VoiceOver with **Cmd+F5** (hold Fn as well if required).
  Navigate with **Control+Option+Left/Right** and activate with
  **Control+Option+Space**. For the separate plain Tab check, enable **Keyboard
  Navigation** in **System Settings → Keyboard** if needed. Window launch,
  persistence and VoiceOver are **pending** on a macOS desktop.

### Recorded Linux smoke test

On 2026-11-28, Hyprland 0.56.2 on Omarchy mapped two native Wayland Neocicu
windows (not XWayland): one at launch and one after a clean Ctrl+Q exit.
`wtype` sent real window keyboard events and a libatspi client inspected the
live tree on a private accessibility bus (at-spi2-core 2.62.1, temporary
`XDG_DATA_HOME`). Recorded:

- Ctrl+5 focused the `Source: Workspace` radio button; Shift+Tab focused
  `Source: Project`. Escape after selecting a source and destination restored
  focus to the `Organize Panels` button and left tab bounds and selection
  unchanged.
- The keyboard moved Activity from a separate pane (its tab was at y=758
  versus Workspace's y=72 in AT-SPI window coordinates) to the same row after
  Workspace (both y=72). Ctrl+2 made Workspace active. On relaunch with
  the new `app.ron`, both the group order and Workspace selection were restored.
- The AT-SPI `click` action opened the named dialog, selected Inspector and
  Workspace, and invoked **Move left of destination**. Inspector ended up to
  the left of Workspace and focus returned to the organizer button.

No GNOME Orca screen reader was available on this Linux host. This was a
native AT-SPI check, not verification of spoken output or reader commands.
