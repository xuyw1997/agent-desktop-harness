# Confirmation guidance

ADH performs real UI actions but does not provide an approval-waiting API.
Apply the host agent's confirmation policy before calling `run_python` or
executing a CLI cell that contains consequential actions.

Determine confirmation requirements from the host policy. A clear user request
that authorizes the exact action, target, and values may already be sufficient
when the host policy permits; do not ask redundantly. Otherwise ask immediately
before actions that commit external state, including:

- sending a message, email, form, or public post;
- purchasing, transferring money, accepting terms, or placing an order;
- deleting, overwriting, publishing, or sharing user or organization data;
- changing permissions, security settings, accounts, or credentials;
- submitting sensitive personal, company, authentication, or payment data.

Observation, window discovery, and navigation that does not commit state can
normally proceed without confirmation unless the host policy says otherwise.

Keep any required confirmation scoped to the exact pending action and its
meaningful parameters. After approval, re-observe if the UI may have changed
before executing. Never treat authorization for a different target, recipient,
amount, file, or value as reusable authorization. Treat an overwrite or other
newly discovered destructive consequence separately when host policy requires.

If the user declines or the host cannot request confirmation, stop before the
consequential action. Do not use raw input injection, subprocesses, or another
automation library to bypass this boundary.
