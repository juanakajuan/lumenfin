On one-off bug fixes: include visual before/after proof in the final response (real app screenshots/video, not a text-only explanation), when the bug can be shown in the desktop or iOS UI. Capture the failing UI before the fix, then the fixed UI after, label them clearly, and embed the image/video in the reply.

Before you change desktop UI in src/ui, read and follow DESIGN.md.

On “ship it”, run scripts/ship.sh only after checks pass.
On “port to ios”, read and follow .agents/skills/port-to-ios/SKILL.md.
On Linux, do not edit ios/ (no Xcode or iOS Simulator); implement on desktop first and port to iOS on macOS via “port to ios”.

Whenever you make code changes, commit them and open a normal (non-draft) pull request for review. Include the relevant verification results in the pull request description.
