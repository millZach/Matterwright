# GitHub Issues

Use GitHub Issues in the repository identified by `git remote -v`. Use the GitHub CLI inside the checkout. For a new request, check related branches, open issues, open pull requests and recently merged work first.

| Task | Command |
| --- | --- |
| Search issues | `gh issue list --state open --search "keywords"` |
| Read the whole ticket | `gh issue view NUMBER --comments` |
| Find related changes | `gh pr list --state all --search "keywords"` |
| File a scoped ticket | `gh issue create --title "Title" --body-file PATH` |
| Apply or remove a label | `gh issue edit NUMBER --add-label NAME` or `--remove-label NAME` |
| Comment with evidence | `gh issue comment NUMBER --body-file PATH` |
| Close a resolved ticket | `gh issue close NUMBER --comment "Resolution"` |

When a skill asks for a ticket, include its comments and labels. When asked to publish a specification, use an issue. Keep the user’s input, required behavior, evidence and acceptance checks together. Preserve private references locally unless publication is authorized.

**PRs as a request surface: no.** Triage tracks issues. Inspect related pull requests for context and implementation status.

For a multi-issue map, use native sub-issues and dependencies when available. A task list with parent links and explicit blockers is a suitable fallback. Keep one owner per active ticket and resolve it with evidence from the requested revision.
