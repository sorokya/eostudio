# What makes professional development tools productive and pleasant

Research for EO Studio: what IDEs and desktop development tools do that makes them fast,
trustworthy and pleasant for repeat use. Sources are primary guidance from Microsoft (Windows
UX Interaction Guidelines, Visual Studio UX Guidelines), VS Code UX Guidelines and user docs,
JetBrains IntelliJ IDEA docs and UI Guidelines, and Nielsen Norman Group articles.

Applied later to EO Studio's shell, Start page, dialogs, record/map/quest editors, Problems,
Git, Build and Output surfaces (see [DESIGN.md](../../DESIGN.md) §6 and
[docs/ux-review/](../ux-review/)).

## 1. Principles

### 1. Show system state continuously
**Principle:** The interface should always make clear what is selected, what is editable, what
has unsaved changes, and what the tool is doing.  
**Why:** Users need to predict the result of their next action and trust that long work is not
stuck; unclear state leads to wrong edits and repeated actions.  
**Examples:** VS Code puts workspace status, problems and background progress on the status
bar; JetBrains marks temporary vs permanent run configurations and errors on their icons;
Visual Studio shows active document tabs and active tool windows distinctly.  
**Sources:** [VS Code Status Bar](https://code.visualstudio.com/api/ux-guidelines/status-bar),
[JetBrains run/debug configurations](https://www.jetbrains.com/help/idea/run-debug-configuration.html),
[Visual Studio Composite Patterns](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/composite-patterns-for-visual-studio?view=vs-2022),
[Nielsen Norman Group (NN/g) Heuristic 1](https://www.nngroup.com/articles/ten-usability-heuristics/).

### 2. Keep users in control with undo, redo and a clear exit
**Principle:** Every non-trivial action should be reversible or have an obvious escape, and
confirmation should be reserved for rare, serious, hard-to-undo actions.  
**Why:** Reversibility lowers the cost of mistakes and encourages exploration; routine
confirmations train users to click through warnings without reading.  
**Examples:** Microsoft recommends undo or the Recycle Bin instead of deleting confirmations,
and helpful error text should give a problem, cause and solution; JetBrains distinguishes
inspections (problems with quick fixes) from intentions (safe improvements); Gmail shows an
Undo action for destructive mail actions.  
**Sources:** [Microsoft Confirmations](https://learn.microsoft.com/en-us/windows/win32/uxguide/mess-confirm),
[NN/g Confirmation Dialogs](https://www.nngroup.com/articles/confirmation-dialog/),
[JetBrains intention actions](https://www.jetbrains.com/help/idea/intention-actions.html),
[NN/g Preventing User Errors: Mistakes](https://www.nngroup.com/articles/user-mistakes/).

### 3. Prevent errors before reporting them
**Principle:** Prefer constrained controls, good defaults and forgiving formats over
post-hoc error messages.  
**Why:** An error dialog interrupts work and asks the user to repair something the interface
could have made impossible; prevention reduces both error rate and support cost.  
**Examples:** Microsoft recommends sliders, lists and constrained text boxes instead of free
text; JetBrains recommends ignoring impossible input when the constraint is obvious and
validating only when it is not; NN/g shows date pickers and formatted inputs preventing slips.  
**Sources:** [Microsoft Error Messages](https://learn.microsoft.com/en-us/windows/win32/uxguide/mess-error),
[JetBrains Validation Errors](https://plugins.jetbrains.com/docs/intellij/validation-errors.html),
[NN/g Preventing Unconscious Slips](https://www.nngroup.com/articles/slips/).

### 4. Use good defaults and smart auto-detection
**Principle:** Pre-fill the most common or safest choice, detect what can be detected, and let
users change it later.  
**Why:** Defaults are what most users keep; they also teach the expected format and remove
questions from setup flows.  
**Examples:** NN/g notes users rarely customize and rely on defaults; VS Code auto-detects
npm, Gulp, Grunt and Jake tasks and writes `tasks.json` for them; JetBrains' project import
detects build configurations such as Gradle or Maven and pre-configures the project.  
**Sources:** [NN/g The Power of Defaults](https://www.nngroup.com/articles/the-power-of-defaults/),
[VS Code Tasks](https://code.visualstudio.com/docs/debugtest/tasks),
[JetBrains Import projects](https://www.jetbrains.com/help/idea/import-project-or-module-wizard.html).

### 5. Disclose progressively
**Principle:** Show the essential options first and reveal advanced settings, details and
secondary commands on request.  
**Why:** This keeps the common path scannable for novices and experts while preserving depth
for rare cases.  
**Examples:** Microsoft uses More/Fewer and Show/Hide details controls; NN/g cites the print
dialog as the classic split between common settings and advanced options; VS Code moves
secondary editor actions into an overflow menu and uses quick picks for short multi-step input.  
**Sources:** [Microsoft Progressive Disclosure Controls](https://learn.microsoft.com/en-us/windows/win32/uxguide/ctrl-progressive-disclosure-controls),
[NN/g Progressive Disclosure](https://www.nngroup.com/articles/progressive-disclosure/),
[VS Code Editor Actions](https://code.visualstudio.com/api/ux-guidelines/editor-actions),
[VS Code Quick Picks](https://code.visualstudio.com/api/ux-guidelines/quick-picks).

### 6. Prefer recognition over recall
**Principle:** Put names, icons, recent items, searchable pickers and contextual hints in the
interface instead of requiring users to remember IDs, shortcuts or prior steps.  
**Why:** Working memory is small; visible cues lower cognitive load and prevent wrong choices.  
**Examples:** JetBrains Search Everywhere shows recent files when empty and supports synonyms,
scopes and action search; VS Code Quick Pick supports icons, descriptions, details and a
"create new" item; VS Code editor breadcrumbs show the path and current symbol.  
**Sources:** [NN/g Recognition Rather than Recall](https://www.nngroup.com/articles/ten-usability-heuristics/),
[JetBrains Search Everywhere](https://www.jetbrains.com/help/idea/searching-everywhere.html),
[VS Code Quick Picks](https://code.visualstudio.com/api/ux-guidelines/quick-picks),
[VS Code User Interface](https://code.visualstudio.com/docs/editing/getting-started/userinterface).

### 7. Speak the user's language
**Principle:** Use task words, plain names and specific object names, not internal
architecture, file codes or protocol jargon.  
**Why:** Users act on goals, not implementation details; technical wording hides the cause and
the fix.  
**Examples:** Microsoft tells writers to describe problems from the user's point of view and
avoid "error", "failure", "invalid" and "illegal"; JetBrains shows "Cannot run git.exe. The
file is not found." instead of an internal stack; NN/g advises human-readable labels and pushing
meaningless IDs out of the primary position.  
**Sources:** [Microsoft Error Messages](https://learn.microsoft.com/en-us/windows/win32/uxguide/mess-error),
[JetBrains Validation Errors](https://plugins.jetbrains.com/docs/intellij/validation-errors.html),
[NN/g Top 10 Application-Design Mistakes](https://www.nngroup.com/articles/top-10-application-design-mistakes/).

### 8. Be consistent and follow platform conventions
**Principle:** Use the same labels, placement, shortcuts and control behavior for the same
action everywhere, and follow desktop conventions users already know.  
**Why:** Consistency lets users transfer habits between screens and reduces learning cost;
violations are a common source of mistakes.  
**Examples:** Microsoft gives standard menu categories and shortcut assignments (Ctrl+S,
Ctrl+Z, F2 rename) and standard button order; Visual Studio reuses standard dialogs, tab
order and keyboard behavior; NN/g warns that inconsistent rules and moving controls confuse
even expert users.  
**Sources:** [Microsoft Menus](https://learn.microsoft.com/en-us/windows/win32/uxguide/cmd-menus),
[Microsoft Keyboard](https://learn.microsoft.com/en-us/windows/win32/uxguide/inter-keyboard),
[Visual Studio UX Guidelines](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/visual-studio-user-experience-guidelines?view=vs-2022),
[NN/g Top 10 Application-Design Mistakes](https://www.nngroup.com/articles/top-10-application-design-mistakes/).

### 9. Make keyboard-first speed an optional overlay
**Principle:** Every primary task should have a discoverable keyboard route, and frequent
actions should have shortcuts shown next to commands without cluttering the novice UI.  
**Why:** Experts stay in flow and avoid mouse travel; beginners can ignore shortcuts until
they are ready.  
**Examples:** VS Code puts all commands in the Command Palette and shows shortcuts in menus;
JetBrains opens navigation, files, symbols and actions from double-Shift and dedicated
shortcuts, and lets shortcuts be assigned from search results; Microsoft distinguishes access
keys for all controls from shortcut keys for frequent commands.  
**Sources:** [VS Code Command Palette](https://code.visualstudio.com/api/ux-guidelines/command-palette),
[JetBrains Search Everywhere](https://www.jetbrains.com/help/idea/searching-everywhere.html),
[Microsoft Keyboard](https://learn.microsoft.com/en-us/windows/win32/uxguide/inter-keyboard),
[NN/g UI Accelerators](https://www.nngroup.com/articles/ui-accelerators/).

### 10. Make errors local, specific and actionable
**Principle:** Show errors next to the field or object that caused them, say what happened,
why, and how to fix it, and keep the user's input.  
**Why:** Contextual feedback removes guesswork and avoids modal interruptions; users can correct
without starting over.  
**Examples:** JetBrains validates fields inline with a red outline and error tooltip, focuses
the first invalid field on submit, and hides the error as soon as it is fixed; Microsoft keeps
incorrect input and selects it for quick correction; VS Code uses inline squiggles, light-bulb
quick fixes and a Problems panel.  
**Sources:** [JetBrains Validation Errors](https://plugins.jetbrains.com/docs/intellij/validation-errors.html),
[Microsoft Error Messages](https://learn.microsoft.com/en-us/windows/win32/uxguide/mess-error),
[Visual Studio Notifications and Progress](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/notifications-and-progress-for-visual-studio?view=vs-2022).

### 11. Use the lightest-weight feedback that works
**Principle:** Choose status bar, inline notice, infobar, notification, output log or modal
according to urgency and context; never use a modal when non-blocking feedback suffices.  
**Why:** Interruptions break flow; ambient feedback keeps the context available while still
informing the user.  
**Examples:** VS Code's notification decision tree puts low-priority progress in the status bar
and modal input only where immediate action is required; Visual Studio documents a decision
table for modal errors, infobars, status bar, error list, squiggles and light bulbs; Microsoft
says modal dialogs are for critical or infrequent one-off tasks.  
**Sources:** [VS Code Notifications](https://code.visualstudio.com/api/ux-guidelines/notifications),
[Visual Studio Notifications and Progress](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/notifications-and-progress-for-visual-studio?view=vs-2022),
[Microsoft Dialog Boxes](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-dialog-box).

### 12. Make long operations visible, bounded and cancelable
**Principle:** Give immediate feedback, say what is happening, show progress that never jumps
backward, and offer Cancel or Stop when the wait is more than a few seconds.  
**Why:** Users need to distinguish working from frozen, estimate whether to wait, and keep
working on other things.  
**Examples:** Microsoft uses a determinate bar for bounded work, labels the current step above
the bar, and uses Cancel only when it restores the previous state; Visual Studio shows subtle
progress in the status bar and more prominent progress in a dialog; VS Code recommends a
progress notification with a details link and cancel action only as a last resort.  
**Sources:** [Microsoft Progress Bars](https://learn.microsoft.com/en-us/windows/win32/uxguide/progress-bars),
[Microsoft Dialog Boxes](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-dialog-box),
[Visual Studio Notifications and Progress](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/notifications-and-progress-for-visual-studio?view=vs-2022),
[VS Code Notifications](https://code.visualstudio.com/api/ux-guidelines/notifications).

### 13. Preserve the user's context, layout and state
**Principle:** Remember layout, open documents, column widths, selection and per-project
settings across sessions, and restore them without surprise.  
**Why:** Rebuilding workspace state wastes time every session and makes tool use feel fragile.  
**Examples:** VS Code restores the folder, layout and open files on restart and lets users drag
views and panels between regions, remembering the layout; Visual Studio persists window
configurations per user; Microsoft restores dialog size, location and state on redisplay.  
**Sources:** [VS Code User Interface](https://code.visualstudio.com/docs/editing/getting-started/userinterface),
[VS Code Custom Layout](https://code.visualstudio.com/docs/configure/custom-layout),
[Visual Studio Composite Patterns](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/composite-patterns-for-visual-studio?view=vs-2022),
[Microsoft Dialog Boxes](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-dialog-box).

### 14. Design first-run for immediate productivity
**Principle:** Let users become productive with as few questions as possible; put the minimum
required setup on the first screen and choose safe defaults for everything else.  
**Why:** Questions are hurdles, not choices; long setup flows delay value and increase
abandonment.  
**Examples:** Microsoft's first-experience guidance says avoid forced configuration and
tutorials, choose safe defaults and defer optional settings; VS Code Welcome views and
walkthroughs offer a primary action and optional learning; NN/g's empty-state guidance tells
users what belongs in an empty area and gives a direct path to fill it.  
**Sources:** [Microsoft First Experience](https://learn.microsoft.com/en-us/windows/win32/uxguide/exper-first-exper),
[VS Code Views](https://code.visualstudio.com/api/ux-guidelines/views),
[VS Code Walkthroughs](https://code.visualstudio.com/api/ux-guidelines/walkthroughs),
[NN/g Designing Empty States](https://www.nngroup.com/articles/empty-state-interface-design/).

### 15. Help in context, not forced tutorials
**Principle:** Provide short, dismissible, re-findable help at the moment of need, with a
longer optional walkthrough instead of an intrusive tour.  
**Why:** Users skip tours and forget them; just-in-time hints are more memorable and do not
block the task.  
**Examples:** VS Code walkthroughs are optional checklists with actions; NN/g recommends pull
revelations (tooltips, coach marks shown only in relevant context) over push tutorials; Visual
Studio uses light-bulb quick actions next to the problem; Microsoft says to use specific,
concise help links, not generic Help.  
**Sources:** [VS Code Walkthroughs](https://code.visualstudio.com/api/ux-guidelines/walkthroughs),
[NN/g Onboarding Tutorials vs Contextual Help](https://www.nngroup.com/articles/onboarding-tutorials/),
[Visual Studio Notifications and Progress](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/notifications-and-progress-for-visual-studio?view=vs-2022),
[Microsoft UX Checklist](https://learn.microsoft.com/en-us/windows/win32/uxguide/top-violations).

### 16. Make property and record editors task-oriented
**Principle:** Group fields by the user's task, name them in user terms, keep familiar fields
in a consistent place, and preview the result where useful.  
**Why:** A dump of low-level settings makes users guess which field matters; task grouping
and previews turn editing into informed choices.  
**Examples:** Microsoft's property-window guidance says present properties by user goals, not
technology, make tab labels specific, and show previews; JetBrains property inspectors commit
immediately while property sheets use OK/Cancel/Apply; VS Code settings require default values
and clear descriptions.  
**Sources:** [Microsoft Property Windows](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-property-win),
[VS Code Settings](https://code.visualstudio.com/api/ux-guidelines/settings),
[JetBrains UI Guidelines](https://plugins.jetbrains.com/docs/intellij/ui-guidelines-welcome.html).

### 17. Make multi-document work and navigation fluid
**Principle:** Support side-by-side documents, fast switching, link following, pinned or
locked contexts, and clear active/inactive cues.  
**Why:** Data and code work spans many related objects; losing context or hunting for an open
tab breaks flow.  
**Examples:** VS Code supports editor groups, split-in-group, grids, pinned tabs, locked groups
and floating windows; JetBrains has a dedicated Find tool window with tabs, preview and
jump-to-source; Microsoft's tab guidance supports tabs for multiple documents and labels them
with document names.  
**Sources:** [VS Code Custom Layout](https://code.visualstudio.com/docs/configure/custom-layout),
[VS Code User Interface](https://code.visualstudio.com/docs/editing/getting-started/userinterface),
[JetBrains Find Tool Window](https://www.jetbrains.com/help/idea/find-tool-window.html),
[Microsoft Tabs](https://learn.microsoft.com/en-us/windows/win32/uxguide/ctrl-tabs).

### 18. Treat speed and responsiveness as features
**Principle:** Search, filtering, opening and switching must feel immediate; virtualize or
async-load large data so typing never stalls.  
**Why:** Every wait interrupts thought; delayed filtering makes search feel unreliable and
users stop using it.  
**Examples:** Microsoft requires instant search to return results within two seconds and
regular search within five; VS Code Quick Open finds files and commands from one fast input;
JetBrains Search Everywhere searches files, actions, symbols, settings and recent items from
one entry point.  
**Sources:** [Microsoft Search Boxes](https://learn.microsoft.com/en-us/windows/win32/uxguide/ctrl-search-boxes),
[VS Code User Interface](https://code.visualstudio.com/docs/editing/getting-started/userinterface),
[JetBrains Search Everywhere](https://www.jetbrains.com/help/idea/searching-everywhere.html),
[NN/g Heuristic 7](https://www.nngroup.com/articles/ten-usability-heuristics/).

## 2. Patterns for development tools

### 2.1 New-project and import flows
- **Start with a functional first page, not a welcome page.** Microsoft says skip Welcome,
  Summary and Congratulations pages unless the task is risky or results are not visible; get to
  the choices immediately. ([Microsoft Wizards](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-wizards),
  [Microsoft UX Checklist](https://learn.microsoft.com/en-us/windows/win32/uxguide/top-violations))
- **Ask the fewest questions; use smart defaults.** A one-page wizard should become a dialog;
  name, location and "create Git repository" should be pre-filled, opt-in, and changeable
  later. ([Microsoft Wizards](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-wizards),
  [JetBrains Create a new project](https://www.jetbrains.com/help/idea/new-project-wizard.html),
  [NN/g The Power of Defaults](https://www.nngroup.com/articles/the-power-of-defaults/))
- **Detect an existing project and pre-configure.** On open/import, analyze the folder; if
  several configurations (e.g. Eclipse and Gradle) are detected, ask the user which to use,
  then apply the detected settings automatically. Offer a simple "Open" and a detailed
  "Import with settings" path only when needed.
  ([JetBrains Import projects](https://www.jetbrains.com/help/idea/import-project-or-module-wizard.html))
- **Validate inputs before starting and keep them on failure.** Check that the source folder
  exists and the target is empty before enabling the action; explain Skip vs Overwrite in plain
  words; preserve choices when going Back; show a specific error at the field, not after a long
  run. ([Microsoft Error Messages](https://learn.microsoft.com/en-us/windows/win32/uxguide/mess-error),
  [JetBrains Validation Errors](https://plugins.jetbrains.com/docs/intellij/validation-errors.html),
  [Microsoft Wizards](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-wizards))
- **End with results, not a dead-end dialog.** Put the detailed report (for example losses or
  warnings) in a tab with a summary and full detail pane; if a minor problem is recoverable,
  present it as a follow-up task in success-oriented language, not an error page.
  ([Microsoft Wizards](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-wizards),
  [JetBrains Problems Tool Window](https://www.jetbrains.com/help/idea/problems-tool-window.html))
- **Start page as navigation, not marketing.** Welcome views should be short, use links/one
  primary action, not promote features, and use clear link text; include recent projects with
  enough identity to recognize them.
  ([VS Code Views](https://code.visualstudio.com/api/ux-guidelines/views),
  [VS Code Walkthroughs](https://code.visualstudio.com/api/ux-guidelines/walkthroughs),
  [NN/g Empty States](https://www.nngroup.com/articles/empty-state-interface-design/))

### 2.2 Build and export configuration
- **Make configurations named, saved, shareable project objects.** JetBrains stores named
  run/debug configurations with templates and default values, supports folders for many
  configurations, and can store them as project files for sharing through version control.
  ([JetBrains Run/debug configurations](https://www.jetbrains.com/help/idea/run-debug-configuration.html))
- **Provide one default action plus variations.** Microsoft recommends split buttons when one
  command is most common and others are variants; VS Code supports a default build task
  (Ctrl+Shift+B), task auto-detection, compound tasks and task groups.
  ([Microsoft Command Buttons](https://learn.microsoft.com/en-us/windows/win32/uxguide/ctrl-command-buttons),
  [VS Code Tasks](https://code.visualstudio.com/docs/debugtest/tasks))
- **Keep build output in the background and route issues to Problems.** VS Code lets a task
  choose whether to reveal the panel and whether to reveal Problems always, on problem or
  never; a problem matcher parses tool output into editor squiggles and the Problems panel.
  ([VS Code Tasks](https://code.visualstudio.com/docs/debugtest/tasks))
- **Choose the right progress surface.** Low-priority background work belongs in the status bar;
  progress that needs attention can move to a progress notification with a details/log link and
  a cancel action. Don't use a status bar alone for critical errors.
  ([VS Code Status Bar](https://code.visualstudio.com/api/ux-guidelines/status-bar),
  [VS Code Notifications](https://code.visualstudio.com/api/ux-guidelines/notifications),
  [Visual Studio Notifications and Progress](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/notifications-and-progress-for-visual-studio?view=vs-2022))
- **Build dialogs should be short, plain and safe.** Use specific button labels ("Build",
  "Build All", "Manage Targets…"), explain options in user terms, disable unavailable actions
  with a visible reason, and let validation block builds only with an explicit override path.
  ([Microsoft Dialog Boxes](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-dialog-box),
  [Microsoft Error Messages](https://learn.microsoft.com/en-us/windows/win32/uxguide/mess-error),
  [Visual Studio UX Guidelines](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/visual-studio-user-experience-guidelines?view=vs-2022))

### 2.3 Problems and validation panels
- **Give Problems a complete loop.** Live updates; filter/group by severity and rule; a
  preview pane showing the problem in context; jump to source (double-click/F4); quick fixes;
  copy description; counts in the status bar; a clear "no problems" empty state.
  ([JetBrains Problems Tool Window](https://www.jetbrains.com/help/idea/problems-tool-window.html),
  [JetBrains Code Inspections](https://www.jetbrains.com/help/idea/code-inspection.html),
  [VS Code Status Bar](https://code.visualstudio.com/api/ux-guidelines/status-bar),
  [NN/g Empty States](https://www.nngroup.com/articles/empty-state-interface-design/))
- **Separate problems from improvements.** JetBrains inspections detect errors and standards
  violations and offer quick fixes; intentions offer safe transformations that are not
  errors. Users can disable individual inspections and configure severity.
  ([JetBrains Intention Actions](https://www.jetbrains.com/help/idea/intention-actions.html),
  [JetBrains Code Inspections](https://www.jetbrains.com/help/idea/code-inspection.html))
- **Use the right validation timing.** Validate disallowed characters and range violations
  immediately on input; validate complex/duplicate values on commit or focus loss; never
  validate empty required fields on focus loss or input; on failed submit, highlight all
  invalid fields, focus the first, and keep values.
  ([JetBrains Validation Errors](https://plugins.jetbrains.com/docs/intellij/validation-errors.html),
  [Microsoft Error Messages](https://learn.microsoft.com/en-us/windows/win32/uxguide/mess-error))
- **Simple forms may disable OK; complex forms should stay enabled.** JetBrains recommends
  disabling confirmation only for simple forms (≤3 fields); complex forms keep the button
  enabled and explain what is missing after the click. Warnings do not block submission and
  should be marked as warnings, not errors.
  ([JetBrains Validation Errors](https://plugins.jetbrains.com/docs/intellij/validation-errors.html))
- **In multi-page dialogs, surface errors on the navigation.** Mark tabs/list items with errors,
  open the first page with an error, and offer a Problems page listing warnings with fix
  options; show the Problems page only when there are problems.
  ([JetBrains Validation Errors](https://plugins.jetbrains.com/docs/intellij/validation-errors.html))
- **Write problem text in user terms.** Describe the specific object and value, state the
  cause if known, give the fix, avoid blame and avoid "error/invalid/illegal"; show raw details
  behind a Details disclosure or in Output.
  ([Microsoft Error Messages](https://learn.microsoft.com/en-us/windows/win32/uxguide/mess-error),
  [NN/g Error-Message Guidelines](https://www.nngroup.com/articles/error-message-guidelines/),
  [JetBrains Inspections writing guidance](https://plugins.jetbrains.com/docs/intellij/inspections.html))

### 2.4 Command palettes and search
- **Make the Command Palette the complete command index.** Clear verb-based names, consistent
  category prefixes, keyboard shortcuts where appropriate, no emojis, and never overwrite
  standard shortcuts.
  ([VS Code Command Palette](https://code.visualstudio.com/api/ux-guidelines/command-palette),
  [VS Code User Interface](https://code.visualstudio.com/docs/editing/getting-started/userinterface),
  [NN/g UI Accelerators](https://www.nngroup.com/articles/ui-accelerators/))
- **Let one entry point search everything.** JetBrains Search Everywhere finds files, actions,
  classes, symbols, settings (type `/`), plugins, Git items and text; supports synonyms, scope
  tabs, filters and recent files when empty; actions can be run or given a shortcut without
  leaving the popup.
  ([JetBrains Search Everywhere](https://www.jetbrains.com/help/idea/searching-everywhere.html))
- **Design Quick Pick/list pickers well.** Use icons, description for current value, detail for
  brief context, a create-new option, separators for groups, titles with step counts for short
  multi-step flows; don't use them for long wizards.
  ([VS Code Quick Picks](https://code.visualstudio.com/api/ux-guidelines/quick-picks))
- **Filter boxes are search boxes.** Instant filtering, a prompt/placeholder describing scope,
  a clear button, selected text on focus; include every panel (tree, entity list, picker,
  Problems). Show why a result list is empty and how to clear filters.
  ([Microsoft Search Boxes](https://learn.microsoft.com/en-us/windows/win32/uxguide/ctrl-search-boxes),
  [NN/g Empty States](https://www.nngroup.com/articles/empty-state-interface-design/))
- **Show shortcuts where users look.** Right-align shortcuts in menus or show them in
  tooltips and toolbars; keep shortcut meanings consistent; offer a shortcut cheat sheet in
  Help.
  ([NN/g UI Accelerators](https://www.nngroup.com/articles/ui-accelerators/),
  [Microsoft Keyboard](https://learn.microsoft.com/en-us/windows/win32/uxguide/inter-keyboard))

### 2.5 Multi-document tabs and docking
- **Tabs should identify documents and state.** Use document names; show a dirty marker on
  edited documents; only closable documents get a close affordance; preserve tab order and
  active tab; closing the active tab returns to the most-recently-used tab, not always the
  first. Keep context tabs that users expect; remove inapplicable tabs rather than disable
  them. ([Microsoft Tabs](https://learn.microsoft.com/en-us/windows/win32/uxguide/ctrl-tabs),
  [Visual Studio Composite Patterns](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/composite-patterns-for-visual-studio?view=vs-2022),
  [VS Code Custom Layout](https://code.visualstudio.com/docs/configure/custom-layout))
- **Support splitting and moving documents.** VS Code supports side-by-side and grid editor
  groups, split-in-group, drag/drop between groups, floating windows, pinned tabs and locked
  groups; window layout, folder and open files are restored on restart.
  ([VS Code User Interface](https://code.visualstudio.com/docs/editing/getting-started/userinterface),
  [VS Code Custom Layout](https://code.visualstudio.com/docs/configure/custom-layout))
- **Make panels dockable and rearrangable.** Views can be dragged between Primary/Secondary
  Side Bars and the Panel, panel position/alignment is configurable, panel size can be
  maximized, and a Reset Layout command exists; Visual Studio persists window layouts per user
  and marks active vs inactive tabs/tool windows clearly.
  ([VS Code Custom Layout](https://code.visualstudio.com/docs/configure/custom-layout),
  [Visual Studio Composite Patterns](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/composite-patterns-for-visual-studio?view=vs-2022),
  [Microsoft Dialog Boxes](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-dialog-box))
- **Save and restore workspace state.** Remember layout, dock sizes, panel columns, expansion,
  open documents and active tab per user/project; provide a clear reset to defaults; avoid
  letting temporary panel sizes overwrite the normal layout.
  ([VS Code User Interface](https://code.visualstudio.com/docs/editing/getting-started/userinterface),
  [VS Code Custom Layout](https://code.visualstudio.com/docs/configure/custom-layout),
  [Visual Studio Composite Patterns](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/composite-patterns-for-visual-studio?view=vs-2022))
- **Keep focus and selection distinct.** The active document/tool window and the focused control
  need separate visible cues; retain latent selection in the last active document. Focus must
  always be visible and Tab order must follow visual reading order (left-to-right, top-to-bottom)
  without trapping focus in grids or leaking into background panels.
  ([Visual Studio Composite Patterns](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/composite-patterns-for-visual-studio?view=vs-2022),
  [Microsoft Keyboard](https://learn.microsoft.com/en-us/windows/win32/uxguide/inter-keyboard),
  [Visual Studio Evaluation Checklist](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/evaluation-tools-for-visual-studio?view=vs-2022))

### 2.6 Property and record editors
- **Inspector vs property sheet commit model.** A persistent inspector/property pane commits
  immediately (no OK/Cancel/Apply); a modal property sheet uses delayed commit with OK/Cancel
  and Apply only when changes have evaluable visible effects; Apply is enabled only when there
  are pending changes and never on owned sheets.
  ([Microsoft Property Windows](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-property-win))
- **Organize by task, not schema dump.** General/first page shows object identity and the most
  common properties; Advanced is last and only for genuinely uncommon tasks; use specific tab
  names, not General/Advanced/Settings; keep the same property on the same page across object
  types; put dependent settings on one page.
  ([Microsoft Property Windows](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-property-win))
- **Show previews and in-context help.** Preview the effect of settings on the page or in the
  document; provide field help in plain sentences; offer Restore Defaults when settings are
  complex; use a specific help link, not generic Help.
  ([Microsoft Property Windows](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-property-win))
- **Edit references with pickers, not raw IDs.** Use constrained controls; show icon + name;
  make pickers searchable and allow creating a missing item; show mixed values for
  multi-selection; support F2 in-place rename with Enter to commit, Esc to cancel and Undo.
  ([Microsoft Error Messages](https://learn.microsoft.com/en-us/windows/win32/uxguide/mess-error),
  [NN/g Top 10 Application-Design Mistakes](https://www.nngroup.com/articles/top-10-application-design-mistakes/),
  [Visual Studio Composite Patterns](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/composite-patterns-for-visual-studio?view=vs-2022))
- **Make empty/new states teach the next step.** When a new record or sub-item has no content
  yet, show what belongs there and a direct "Add/Choose…" action instead of a blank form with
  meaningless zeroes.
  ([NN/g Empty States](https://www.nngroup.com/articles/empty-state-interface-design/),
  [VS Code Views](https://code.visualstudio.com/api/ux-guidelines/views))

### 2.7 Long-running operations and progress
- **Match the indicator to duration.** Microsoft: consider operations over about 2 seconds
  lengthy, use a busy pointer/activity indicator for ~5 seconds or less, a progress bar or
  dialog for longer; over 30 seconds and backgroundable, use a modeless progress dialog;
  very long background tasks may use notification on completion. Visual Studio adds: show a
  busy indicator after 1 second and an explicit progress bar after 10 seconds.
  ([Microsoft Progress Bars](https://learn.microsoft.com/en-us/windows/win32/uxguide/progress-bars),
  [Microsoft Dialog Boxes](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-dialog-box),
  [Visual Studio Evaluation Checklist](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/evaluation-tools-for-visual-studio?view=vs-2022))
- **Use determinate progress whenever bounded.** Even if timing is uncertain, count items/steps
  and fill monotonically; never restart at each step, never go backward, never show 100% until
  done; label the current step above the bar; only show time remaining if reasonably accurate.
  ([Microsoft Progress Bars](https://learn.microsoft.com/en-us/windows/win32/uxguide/progress-bars),
  [Microsoft Wizards](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-wizards))
- **Cancel vs Stop.** Label "Cancel" only if the operation leaves the previous state intact;
  otherwise "Stop" and explain that partial results remain; keep Cancel available, and do not
  steal focus to show progress or completion.
  ([Microsoft Progress Bars](https://learn.microsoft.com/en-us/windows/win32/uxguide/progress-bars),
  [Microsoft Dialog Boxes](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-dialog-box))
- **Details belong in context or Output.** Show progress in context/in a view or status bar;
  a global progress notification is a last resort and should link to logs/details, show step
  names, allow cancel and time out; keep detailed logs in Output/Log file, not the progress bar.
  ([VS Code Notifications](https://code.visualstudio.com/api/ux-guidelines/notifications),
  [VS Code Status Bar](https://code.visualstudio.com/api/ux-guidelines/status-bar),
  [Visual Studio Notifications and Progress](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/notifications-and-progress-for-visual-studio?view=vs-2022))
- **Don't abandon the whole task on recoverable errors.** Gather problems and present them at
  the end with a retry/continue option; show problems clearly in the progress UI/log; close the
  progress UI automatically when the result is obvious.
  ([Microsoft Dialog Boxes](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-dialog-box))

### 2.8 First-run experience
- **Get users productive immediately.** Keep setup limited to what is required; use safe,
  secure defaults; use "recommended"/"advanced" labels instead of extra questions; opt in to
  risky or system-changing options.
  ([Microsoft First Experience](https://learn.microsoft.com/en-us/windows/win32/uxguide/exper-first-exper))
- **No forced tour or feature ads.** Avoid tutorials at first launch and feature-advertisement
  notifications; prefer contextual pull revelations that are dismissible and re-findable.
  ([Microsoft First Experience](https://learn.microsoft.com/en-us/windows/win32/uxguide/exper-first-exper),
  [NN/g Onboarding Tutorials vs Contextual Help](https://www.nngroup.com/articles/onboarding-tutorials/))
- **Design empty states.** Every empty pane should communicate status, teach what belongs
  there and provide a direct action; never show a blank area or a misleading "no records" while
  still loading.
  ([NN/g Empty States](https://www.nngroup.com/articles/empty-state-interface-design/))
- **Offer optional, short learning.** VS Code walkthroughs are multi-step checklists with
  actions and rich content; use one walkthrough, few steps, verb-labeled actions; keep the
  Welcome/Start page focused on New/Open/Import and recent projects.
  ([VS Code Walkthroughs](https://code.visualstudio.com/api/ux-guidelines/walkthroughs),
  [VS Code Views](https://code.visualstudio.com/api/ux-guidelines/views))
- **Restore the last working state.** Reopen the folder, layout and open files on launch, and
  make the first window immediately usable instead of starting with a modal or empty void.
  ([VS Code User Interface](https://code.visualstudio.com/docs/editing/getting-started/userinterface),
  [VS Code Custom Layout](https://code.visualstudio.com/docs/configure/custom-layout))

## 3. Anti-patterns to avoid

- **Modal for everything.** Don't use modal dialogs for routine editing, messages, or any
  action that does not require an immediate decision; they cover context and interrupt flow.
  ([VS Code Notifications](https://code.visualstudio.com/api/ux-guidelines/notifications),
  [NN/g Top 10 Application-Design Mistakes](https://www.nngroup.com/articles/top-10-application-design-mistakes/),
  [Microsoft Dialog Boxes](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-dialog-box))
- **Confirmation fatigue.** Avoid "Are you sure?" on routine actions; never use vague
  confirmations, default Yes for destructive actions, or confirmation as a substitute for undo.
  ([NN/g Confirmation Dialogs](https://www.nngroup.com/articles/confirmation-dialog/),
  [Microsoft Confirmations](https://learn.microsoft.com/en-us/windows/win32/uxguide/mess-confirm))
- **Overwarning.** Do not show warnings that are irrelevant, not actionable or repeated;
  warning fatigue makes real risks invisible.
  ([Microsoft Warning Messages](https://learn.microsoft.com/en-us/windows/win32/uxguide/mess-warn),
  [NN/g Confirmation Dialogs](https://www.nngroup.com/articles/confirmation-dialog/))
- **Wizard overuse and long linear flows.** Don't turn option collection into a wizard when a
  dialog/tabbed dialog or inline editing is lighter; don't add Welcome/Summary/Congratulation
  pages that only make users click Next.
  ([Microsoft Wizards](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-wizards),
  [Microsoft Dialog Boxes](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-dialog-box))
- **Option walls and dumping grounds.** Don't put every low-level setting on the main screen,
  put unrelated options in "General"/"Advanced"/"Settings" tabs, make settings on one page
  change another, or use a junk-drawer "More…"/"…" menu with no information scent.
  ([Microsoft Property Windows](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-property-win),
  [NN/g Top 10 Application-Design Mistakes](https://www.nngroup.com/articles/top-10-application-design-mistakes/),
  [Microsoft Progressive Disclosure Controls](https://learn.microsoft.com/en-us/windows/win32/uxguide/ctrl-progressive-disclosure-controls))
- **Hidden features and unlabeled icons.** Don't make commands available only through context
  menus or shortcuts, rely on unlabeled or non-standard icons, or use tiny click targets and
  weak button affordances.
  ([Microsoft Menus](https://learn.microsoft.com/en-us/windows/win32/uxguide/cmd-menus),
  [NN/g Top 10 Application-Design Mistakes](https://www.nngroup.com/articles/top-10-application-design-mistakes/),
  [Microsoft UX Checklist](https://learn.microsoft.com/en-us/windows/win32/uxguide/top-violations))
- **Raw IDs, codes and jargon in the primary UI.** Don't lead tables/forms with meaningless
  numeric IDs, snake_case keys or internal terms like "Illegal value" or "Failed to".
  ([NN/g Top 10 Application-Design Mistakes](https://www.nngroup.com/articles/top-10-application-design-mistakes/),
  [Microsoft Error Messages](https://learn.microsoft.com/en-us/windows/win32/uxguide/mess-error),
  [JetBrains Validation Errors](https://plugins.jetbrains.com/docs/intellij/validation-errors.html))
- **Blank or misleading empty panes.** Don't leave an empty panel blank, show "No records"
  while still loading, or omit the action that would populate it.
  ([NN/g Empty States](https://www.nngroup.com/articles/empty-state-interface-design/),
  [VS Code Views](https://code.visualstudio.com/api/ux-guidelines/views))
- **Silent or badly behaved waits.** Don't show no feedback for >1–2 s work, use an
  indeterminate bar when work is bounded, restart/backtrack a progress bar, steal focus on
  completion, or leave a progress notification forever.
  ([Visual Studio Notifications and Progress](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/notifications-and-progress-for-visual-studio?view=vs-2022),
  [Microsoft Progress Bars](https://learn.microsoft.com/en-us/windows/win32/uxguide/progress-bars),
  [VS Code Notifications](https://code.visualstudio.com/api/ux-guidelines/notifications))
- **Notification spam and first-run promotion.** Don't repeat notifications, use them for
  promotions or first-install feedback, or send more than one at a time; remove notifications
  when already resolved.
  ([VS Code Notifications](https://code.visualstudio.com/api/ux-guidelines/notifications),
  [Visual Studio Notifications and Progress](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/notifications-and-progress-for-visual-studio?view=vs-2022),
  [Microsoft First Experience](https://learn.microsoft.com/en-us/windows/win32/uxguide/exper-first-exper))
- **Hostile validation.** Don't validate empty required fields on focus loss, show errors in a
  message box instead of beside the field, clear/crash the input on error, shake the form, or
  validate everything only after clicking Save in a complex form by disabling OK.
  ([JetBrains Validation Errors](https://plugins.jetbrains.com/docs/intellij/validation-errors.html),
  [NN/g Error-Message Guidelines](https://www.nngroup.com/articles/error-message-guidelines/))
- **Unclear errors.** Don't say only "Something went wrong" or "Unknown error", put "OK" on
  error messages, blame the user, or show raw exceptions in place of a fix.
  ([Microsoft Error Messages](https://learn.microsoft.com/en-us/windows/win32/uxguide/mess-error),
  [NN/g Error-Message Guidelines](https://www.nngroup.com/articles/error-message-guidelines/))
- **Keyboard traps and inconsistent shortcuts.** Don't let grids consume Tab forever, hide
  focus, change shortcut meanings between screens, use standard shortcuts for non-standard
  actions, or make shortcuts the only route.
  ([Microsoft Keyboard](https://learn.microsoft.com/en-us/windows/win32/uxguide/inter-keyboard),
  [Microsoft Menus](https://learn.microsoft.com/en-us/windows/win32/uxguide/cmd-menus),
  [NN/g UI Accelerators](https://www.nngroup.com/articles/ui-accelerators/))
- **Forgetting user state.** Don't reset layout, dock sizes, filters, selection, scroll, open
  documents or preferences on restart or reload; don't let a modal cover the data being edited.
  ([VS Code Custom Layout](https://code.visualstudio.com/docs/configure/custom-layout),
  [Visual Studio Composite Patterns](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/composite-patterns-for-visual-studio?view=vs-2022),
  [NN/g Top 10 Application-Design Mistakes](https://www.nngroup.com/articles/top-10-application-design-mistakes/))
- **Destructive actions next to confirm buttons.** Don't place Delete/Reset/Close next to
  default Save/Build/OK; separation prevents slips.
  ([NN/g Top 10 Application-Design Mistakes](https://www.nngroup.com/articles/top-10-application-design-mistakes/),
  [Microsoft UX Checklist](https://learn.microsoft.com/en-us/windows/win32/uxguide/top-violations))
- **Uncontrolled auto-run.** Don't run tasks automatically when a folder opens without consent
  or in an untrusted workspace.
  ([VS Code Tasks](https://code.visualstudio.com/docs/debugtest/tasks))

## 4. Assessment checklist

Run each check against every screen and flow. Every row is yes/no; a "No" is a finding.

### 4.1 Shell, status and layout

| # | Check | Source |
|---|---|---|
| 1 | Does the window title or tab bar show the current project and whether there are unsaved changes? | [VS Code Status Bar](https://code.visualstudio.com/api/ux-guidelines/status-bar) |
| 2 | Are active document and active dock/panel clearly distinguished from inactive ones? | [Visual Studio Composite Patterns](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/composite-patterns-for-visual-studio?view=vs-2022) |
| 3 | Is the status bar short, primary/global items on the left, contextual items on the right, with no colour noise? | [VS Code Status Bar](https://code.visualstudio.com/api/ux-guidelines/status-bar) |
| 4 | Does the app restore layout, dock sizes, open documents, active tab, expansion and columns on reopen? | [VS Code User Interface](https://code.visualstudio.com/docs/editing/getting-started/userinterface) |
| 5 | Is there a Reset Layout / Restore Defaults command that is easy to find? | [VS Code Custom Layout](https://code.visualstudio.com/docs/configure/custom-layout) |
| 6 | Can docks be resized, moved, hidden, maximized, and reset; do dock borders and splitters read clearly? | [VS Code Custom Layout](https://code.visualstudio.com/docs/configure/custom-layout) |
| 7 | Does the default layout fit 1024×768 without clipping or unnecessary horizontal scrollbars? | [Microsoft UX Checklist](https://learn.microsoft.com/en-us/windows/win32/uxguide/top-violations) |
| 8 | Are related fields, columns and controls sized to typical content so labels/values are not truncated? | [Microsoft UX Checklist](https://learn.microsoft.com/en-us/windows/win32/uxguide/top-violations) |

### 4.2 Keyboard, focus, command palette and search

| # | Check | Source |
|---|---|---|
| 9 | Can every primary task be completed from the keyboard alone? | [Visual Studio Evaluation Checklist](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/evaluation-tools-for-visual-studio?view=vs-2022) |
| 10 | Is keyboard focus always visible, and does Tab follow visual reading order? | [Microsoft Keyboard](https://learn.microsoft.com/en-us/windows/win32/uxguide/inter-keyboard) |
| 11 | Do Tab and arrow keys escape grids/editors into the surrounding UI instead of trapping focus? | [Microsoft Keyboard](https://learn.microsoft.com/en-us/windows/win32/uxguide/inter-keyboard) |
| 12 | Is there a single "go to anything" / command palette that searches records, maps, files, actions and settings? | [JetBrains Search Everywhere](https://www.jetbrains.com/help/idea/searching-everywhere.html) |
| 13 | Does the palette show recent items when empty, scoped results, icons/names/details, and a create-new action in pickers? | [VS Code Quick Picks](https://code.visualstudio.com/api/ux-guidelines/quick-picks) |
| 14 | Are command names verb-based, clearly grouped, free of emojis, and do they show their shortcuts? | [VS Code Command Palette](https://code.visualstudio.com/api/ux-guidelines/command-palette) |
| 15 | Do menu items, tooltips and command lists show shortcuts, with a shortcut list in Help? | [NN/g UI Accelerators](https://www.nngroup.com/articles/ui-accelerators/) |
| 16 | Do filter/search boxes have a visible prompt, clear button, instant filtering and a meaningful no-results state? | [Microsoft Search Boxes](https://learn.microsoft.com/en-us/windows/win32/uxguide/ctrl-search-boxes) |
| 17 | Do standard shortcuts (Ctrl+S, Ctrl+Z, Ctrl+C/V, F2, Ctrl+F, Del, Esc, Enter) keep their conventional meanings? | [Microsoft Menus](https://learn.microsoft.com/en-us/windows/win32/uxguide/cmd-menus) |
| 18 | Is focus restored to a sensible control when opening/closing dialogs or switching documents? | [Microsoft Dialog Boxes](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-dialog-box) |

### 4.3 Multi-document tabs, panels and navigation

| # | Check | Source |
|---|---|---|
| 19 | Do tabs use short document names, show dirty state, and omit a close glyph on non-closable tabs? | [Microsoft Tabs](https://learn.microsoft.com/en-us/windows/win32/uxguide/ctrl-tabs) |
| 20 | Does closing the active tab return to the previously used tab, not always the first? | [Visual Studio Composite Patterns](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/composite-patterns-for-visual-studio?view=vs-2022) |
| 21 | Does Ctrl+Tab switch in most-recently-used order and Ctrl+Shift+Tab reverse it? | [VS Code User Interface](https://code.visualstudio.com/docs/editing/getting-started/userinterface) |
| 22 | Can documents be opened side by side, split or moved between groups, and can important tabs be pinned? | [VS Code Custom Layout](https://code.visualstudio.com/docs/configure/custom-layout) |
| 23 | Does every reference link navigate to the target and offer a way back (history/back/forward)? | [VS Code User Interface](https://code.visualstudio.com/docs/editing/getting-started/userinterface) |
| 24 | Do inapplicable tabs/panels get removed or explained rather than silently disabled? | [Microsoft Tabs](https://learn.microsoft.com/en-us/windows/win32/uxguide/ctrl-tabs) |
| 25 | Do tool windows/panels remember their own tab, column widths, filter and scroll state? | [Visual Studio Composite Patterns](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/composite-patterns-for-visual-studio?view=vs-2022) |

### 4.4 Project tree, records, property editors and pickers

| # | Check | Source |
|---|---|---|
| 26 | Are records referenced by icon + plain name rather than raw IDs, keys or file codes in primary surfaces? | [NN/g Top 10 Application-Design Mistakes](https://www.nngroup.com/articles/top-10-application-design-mistakes/) |
| 27 | Does the tree have a filter with a visible prompt, keep selection/expansion/scroll on edit or reload, and use plain-language names? | [Microsoft Search Boxes](https://learn.microsoft.com/en-us/windows/win32/uxguide/ctrl-search-boxes) |
| 28 | Are tree/context menus consistent in capitalization, ellipses, shortcut hints, ordering and applicability? | [Microsoft Menus](https://learn.microsoft.com/en-us/windows/win32/uxguide/cmd-menus) |
| 29 | Do editors group fields by user task, in a stable order, with the same field in the same place across record types? | [Microsoft Property Windows](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-property-win) |
| 30 | Do reference fields use a searchable picker with icons/names, allow creating a new target, and show broken refs with a fix? | [VS Code Quick Picks](https://code.visualstudio.com/api/ux-guidelines/quick-picks) |
| 31 | Do properties commit immediately in persistent panels without redundant OK/Apply, and use explicit OK/Cancel only in modal sheets? | [Microsoft Property Windows](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-property-win) |
| 32 | Does each editor show a useful preview or inline explanation for non-obvious fields? | [Microsoft Property Windows](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-property-win) |
| 33 | Do new records / empty grids show what belongs there and a direct add/choose action instead of zeroed blanks? | [NN/g Empty States](https://www.nngroup.com/articles/empty-state-interface-design/) |
| 34 | Do Undo/Redo cover edits, creates, deletes, renames, map strokes and picker changes with one obvious step each? | [Microsoft Confirmations](https://learn.microsoft.com/en-us/windows/win32/uxguide/mess-confirm) |
| 35 | Is F2/Enter/Esc in-place rename supported and does it preserve scroll/selection? | [Visual Studio Composite Patterns](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/composite-patterns-for-visual-studio?view=vs-2022) |

### 4.5 New project, import and build/export

| # | Check | Source |
|---|---|---|
| 36 | Does the Start page show New Project, Open Project and Import prominently, plus recognizable recent projects with missing ones handled? | [VS Code Views](https://code.visualstudio.com/api/ux-guidelines/views) |
| 37 | Does New Project pre-fill name/location and offer Git init as an opt-in, with validation before creating? | [JetBrains Create a new project](https://www.jetbrains.com/help/idea/new-project-wizard.html) |
| 38 | Does Import detect format/schema, ask only when detection is ambiguous, and explain Skip vs Overwrite in plain words? | [JetBrains Import projects](https://www.jetbrains.com/help/idea/import-project-or-module-wizard.html) |
| 39 | Are missing source folders / non-empty targets caught up front with a specific message at the field? | [JetBrains Validation Errors](https://plugins.jetbrains.com/docs/intellij/validation-errors.html) |
| 40 | Are import/export targets named, saved in the project, editable from the build surface, and shareable via git? | [JetBrains Run/debug configurations](https://www.jetbrains.com/help/idea/run-debug-configuration.html) |
| 41 | Is there one obvious default Build plus Build All / per-target choices, with plain labels and disabled-with-reason states? | [Microsoft Command Buttons](https://learn.microsoft.com/en-us/windows/win32/uxguide/ctrl-command-buttons) |
| 42 | Does build/export report detailed results/losses in a tab or panel, with full detail readable and not just a status line? | [Microsoft Wizards](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-wizards) |

### 4.6 Validation, errors and Problems panel

| # | Check | Source |
|---|---|---|
| 43 | Does Problems list live results with severity/rule filters or grouping, counts, preview, jump-to-source and quick fixes? | [JetBrains Problems Tool Window](https://www.jetbrains.com/help/idea/problems-tool-window.html) |
| 44 | Is every Problems message specific (object name, location/value), plain-language, and does it name a fix? | [Microsoft Error Messages](https://learn.microsoft.com/en-us/windows/win32/uxguide/mess-error) |
| 45 | Are duplicate diagnostics grouped with a count and individually navigable places/tooltips? | [JetBrains Problems Tool Window](https://www.jetbrains.com/help/idea/problems-tool-window.html) |
| 46 | Do field errors appear beside the field (not only in a modal), keep the invalid value, and focus the first invalid field? | [JetBrains Validation Errors](https://plugins.jetbrains.com/docs/intellij/validation-errors.html) |
| 47 | Do simple forms disable OK until required fields are filled, while complex forms stay enabled and explain errors on submit? | [JetBrains Validation Errors](https://plugins.jetbrains.com/docs/intellij/validation-errors.html) |
| 48 | Are warnings non-blocking and marked separately from errors, and are empty required fields never validated on blur/input? | [JetBrains Validation Errors](https://plugins.jetbrains.com/docs/intellij/validation-errors.html) |
| 49 | Does the Problems panel have an explicit empty state ("No problems") and clear/export/copy actions? | [NN/g Empty States](https://www.nngroup.com/articles/empty-state-interface-design/) |
| 50 | Are raw technical details kept behind Details/Output, while the main message is actionable and blameless? | [NN/g Error-Message Guidelines](https://www.nngroup.com/articles/error-message-guidelines/) |

### 4.7 Long-running operations, notifications and dialogs

| # | Check | Source |
|---|---|---|
| 51 | Does work over ~1 s show a busy cue, over ~5 s a progress indicator, and long background work stay non-modal? | [Visual Studio Notifications and Progress](https://learn.microsoft.com/en-us/visualstudio/extensibility/ux-guidelines/notifications-and-progress-for-visual-studio?view=vs-2022) |
| 52 | Does bounded progress move monotonically, label the current step, never reach 100% early, and offer Cancel/Stop? | [Microsoft Progress Bars](https://learn.microsoft.com/en-us/windows/win32/uxguide/progress-bars) |
| 53 | Does completion avoid stealing focus, close automatically when obvious, and keep details in Output/logs? | [Microsoft Dialog Boxes](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-dialog-box) |
| 54 | Are notifications rare, one-at-a-time, never promotional, dismissible, and auto-removed when resolved? | [VS Code Notifications](https://code.visualstudio.com/api/ux-guidelines/notifications) |
| 55 | Do dialog titles match the launching command, buttons use specific verb labels, Esc cancel, Enter default, and focus start on the likely control? | [Microsoft Dialog Boxes](https://learn.microsoft.com/en-us/windows/win32/uxguide/win-dialog-box) |
| 56 | Are destructive actions separated from default buttons, non-default, and confirmed only when serious/irreversible? | [Microsoft Confirmations](https://learn.microsoft.com/en-us/windows/win32/uxguide/mess-confirm) |
| 57 | Does the first run avoid forced tours/promotions, keep setup minimal, and make the main window productive immediately? | [Microsoft First Experience](https://learn.microsoft.com/en-us/windows/win32/uxguide/exper-first-exper) |

## Source list

Primary pages cited above:

- Microsoft Windows UX Interaction Guidelines: error messages, warning messages, confirmations,
  command buttons, dialog boxes, wizards, property windows, progress bars, progressive
  disclosure, menus, keyboard, UX checklist, first experience, search boxes, tabs.
- Microsoft Visual Studio UX Guidelines: user experience guidelines, notifications and
  progress, evaluation/craftsmanship checklist, composite patterns.
- VS Code UX Guidelines: command palette, quick picks, notifications, status bar, views,
  settings, walkthroughs, editor actions; VS Code docs: user interface, custom layout, tasks.
- JetBrains IntelliJ IDEA docs: Search Everywhere, intention actions, code inspections, new
  project, import projects, notifications, Problems tool window, run/debug configurations,
  Find tool window; JetBrains UI Guidelines and plugin SDK: validation errors, inspections text
  guidance.
- Nielsen Norman Group: 10 usability heuristics, progressive disclosure, power of defaults,
  UI accelerators, confirmation dialogs, top 10 application-design mistakes, error-message
  guidelines, flexibility/efficiency, onboarding tutorials vs contextual help, designing empty
  states, preventing user errors (slips and mistakes).
