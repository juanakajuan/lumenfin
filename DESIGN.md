# Desktop design rules

These rules cover the Linux desktop UI in `src/ui`. The iOS app follows its own platform conventions, and the video player has its own controls.

Posters and artwork are the loudest thing on a page. Controls stay quiet until someone needs them.

## Color

Use the tokens in `src/ui/theme.rs`. Do not write raw color values in page code.

| Token | Meaning |
|---|---|
| `ACCENT` | Primary action, current selection, saved title |
| `ACTION` | Watched, online or connected |
| `WARNING` | Something failed but can be retried |
| `DANGER` | Error text, or a destructive action that needs confirming |
| `ON_MEDIA_*` | Anything drawn over artwork or a dark scrim |

- **Artwork is dark in every theme.** The Paper theme has dark foreground colors, so `FG_*` text disappears over a scrim. Use `ON_MEDIA_*` there. Popup menus over artwork have their own background and keep `FG_*`.
- **Color is never the only signal.** Pair it with an icon, a label or a count.

## Pages

- Start with `page_title`, aligned left. Put filters on the same row.
- Use flat rows with a thin divider. Do not put a box inside a box.
- Use one accent button per page or dialog. Row actions use `surface_pill_btn` or `quiet_btn`.
- Align poster captions left: the title on one line, then year and type.
- Use `empty_state` when there is nothing to show. Say what happened and offer the next step.
- Leave out controls that cannot work yet. For example, account security appears only when signed in.

## Choosing a control

| The user is | Use |
|---|---|
| Switching a list between a few views | `filter_chip`, with a count when it helps |
| Picking one of many sources, genres or sort orders | `dropdown_trigger` with a menu |
| Picking one value for a setting | `settings_select` |
| Picking a color or theme | `settings_swatch_chip` |
| Turning something on or off | `toggle_switch` |
| Adjusting a number in steps | `settings_stepper` |

Give each setting one control. Do not add preset buttons beside a stepper.

## Scrolling and menus

- Connect every scroll area to `self.smooth_scroll`.
- Build menus from `menu_surface`, so that they are opaque and content does not show through.
- Menus inside a scrolling pane must not be cut off. `settings_select` handles this.

## Wording

- Name a button after what it does: "Install from URL", "Open details".
- Use the same words for a button and the dialog it opens.
- Write for viewers. Leave out implementation terms.

## Check before you finish

Look at the running app. See `.agents/skills/verify/SKILL.md`.

1. The default dark theme and Paper
2. 100% and 150% zoom at 1280x820
3. Minimalistic and Standard navigation
4. Empty, loading and error states
5. Long titles, and every menu open
