# Bottom bar panels for code plugins

## Status

This document proposes the smallest extension needed for a code plugin to contribute a native panel
in Winc's bottom dock. It is a design proposal for the code plugin architecture described in
[#1220](https://github.com/DEEIX-AI/Winc/issues/1220) and the implementation work in
[#1664](https://github.com/DEEIX-AI/Winc/pull/1664). It does not add runtime behavior yet.

## Motivation

A code plugin can currently provide pages in a tab, the sidebar, or a preview. A plugin that shows
run output, test results, a debugger console, or a build log needs a panel that stays attached to
the workbench and can be resized without creating another native window.

The panel must be owned by Winc. The plugin should describe its page and send UI tree updates over
the existing JSON-RPC process boundary. It should not inspect pixels, send simulated mouse clicks,
or create a Win32 window to imitate a Winc panel.

## Proposed manifest

Add `bottom` to the `where` values of `contributes.pages`.

```json
{
  "type": "code",
  "contributes": {
    "pages": [
      {
        "id": "output",
        "title": "Run output",
        "icon": "winc:terminal",
        "where": "bottom"
      }
    ],
    "buttons": [
      {
        "command": "page:example.output",
        "where": "statusBar",
        "title": "Show run output",
        "icon": "winc:terminal"
      }
    ]
  }
}
```

The new value is deliberately named `bottom` to match the existing page locations `tab`, `sidebar`,
and `preview`. The button location remains `statusBar`, `tabBar`, or `toolbar`. A page location and
a button location are separate concepts.

The first version should not add plugin-controlled geometry. Winc owns the panel height, minimum and
maximum limits, divider dragging, animation, focus, and persistence. This keeps all bottom panels
consistent with the built-in terminal and Git panels.

## Layout behavior

- A bottom page is docked above the status bar and below the editor area.
- Winc shows at most one bottom page at a time. Built-in terminal and Git pages use the same host
  switcher as plugin pages.
- Opening a page activates it and gives focus to its page tree only after a user action.
- Closing a page hides it and sends `winc/pageClosed`. Hiding a page does not terminate the plugin
  process when another contribution from that plugin is active.
- The user controls the panel height with the existing divider. Winc restores the last height per
  workbench, subject to host-defined limits.
- Switching between bottom pages uses the existing panel transition and redraw scheduling. A plugin
  cannot disable or replace that transition.
- A bottom page follows the same visibility rules as other pages. It is not rendered while its host
  panel is hidden, so inactive plugins do not receive per-frame work.

The built-in terminal and Git panel remain available. A plugin page is a peer in the bottom panel
switcher and does not need to discover or click their buttons.

## Protocol and capability negotiation

No new rendering protocol is needed. A bottom page uses the existing page methods and events,
including `winc/render`, `winc/update`, `winc/setTitle`, `winc/focus`, `winc/reveal`,
`winc/pageOpened`, `winc/pageClosed`, `winc/click`, `winc/input`, and `winc/scrolled`.

The host should advertise the placement in `winc/initialize` so a plugin can remain compatible with
older Winc versions.

```json
{
  "capabilities": {
    "pageWhere": ["tab", "sidebar", "preview", "bottom"]
  }
}
```

A plugin that requests `where: "bottom"` on a host without that capability should fail manifest
validation with a clear message. It should not silently turn the page into a tab or a floating
window. The plugin author can publish a manifest range or provide a separate page declaration for
older hosts.

## Focus and input

The host owns keyboard focus transitions. A page receives input only when its bottom panel is the
visible, active page and the user has selected it. Closing the panel clears page focus before the
next page is activated. Existing safeguards for stale page requests, composition, and covered
windows apply unchanged.

The panel divider is a host interaction. It is not exposed as a page node and cannot be captured by
the plugin. This prevents a slow plugin from affecting resizing or animation.

## Performance and safety

- Hidden bottom pages do not get layout or canvas work.
- Page updates remain subject to the existing message, tree-size, pixel, and timeout limits.
- The UI thread never waits for a plugin process while opening, switching, resizing, or closing a
  bottom panel.
- A crashed plugin closes its pages through the normal page lifecycle and leaves the host panel in a
  valid state.
- The permission model and process boundary remain unchanged. A bottom page does not gain access to
  files, terminals, or documents merely because it is docked at the bottom.

## Compatibility and migration

The change can land in three small steps.

1. Add the `bottom` page location to the manifest schema and the capability response.
2. Add the host-side bottom page registry and switcher, reusing the existing page tree renderer and
   panel animation.
3. Add focused tests for manifest validation, capability negotiation, page activation, close
   cleanup, and switching between a built-in panel and a plugin page.

Existing plugins remain unchanged because their manifests use only existing locations. A plugin that
supports both old and new Winc versions can inspect `pageWhere` before contributing its bottom page.

## Non-goals

This proposal does not add web views, arbitrary top-level windows, plugin-owned native controls,
or a second terminal implementation. It also does not change the built-in terminal or Git panel
behavior.

## Open questions

- Should several plugin pages share one bottom tab strip, or should each plugin page expose a
  command and use the existing panel switcher without an additional strip?
- Should the first release persist only the height, or also the last selected bottom page?
- Should a page contribute a preferred initial height after the host has established safe limits?

The implementation should keep these choices in the host so the manifest and JSON-RPC protocol stay
small. The current recommendation is one shared switcher, persisted height, and host-defined initial
size.