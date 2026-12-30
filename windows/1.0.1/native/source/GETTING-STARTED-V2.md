# BibleDesk V2 — getting started (private review)

**Status:** This is a guide to the V2 private candidate, not an announcement of a public release. The public download and the private candidate are different products. Check [release.json](release.json) and the [official download page](https://bibledesk.up.railway.app/download) before choosing an installer. The descriptor in this source pins Windows beta.26 portable ZIP, with hosted sync and public Setup disabled. Do not treat a private executable or test result as an upgrade notice.

## Start here: personal reading, no account

1. Launch only the approved build, using your normal personal library for an accepted release or a **new disposable profile** for private QA. A private test build must never open your existing profile.
2. Open **Read**. Choose an available approved translation, book and chapter. Choose a verse or use the reading search. No church account, Internet connection or AI service is required for local reading.
3. Open **Notebook** for your own notes, highlights and bookmarks. **Prayer Atlas** and **Documents** are personal tools. Review a document before saving; changes may need saving or discarding before you leave a screen.
4. Open **Library** to see available editions. Keep imported editions and their source identities distinct. If a file is unavailable or has changed, restore its exact verified copy or import a separately named edition. Do not overwrite an edition to recover notes.
5. Open **Settings → Local backup**. Choose **Create verified backup**, preserve the backup separately, and use **Verify saved backup** before recovery. A passing integrity check is not proof that the backup is trusted or encrypted. Follow the current build's recovery instructions; do not restore over a live profile during a pilot.

## Optional Church: first explore, then join only if invited

**Read → Church → Explore fictional Church preview** works with sample content and does not enroll or send anything. Leave the preview when finished.

A real connection requires the matching service and approval from its operator. This private candidate is not a public hosted church service. For a controlled pilot:

1. Ask the administrator for the approved service address and port, trusted CA certificate file, account instructions and private invitation. Confirm these through a known, separate channel. Never send account passwords, CA files or invitation tokens to a support mailbox.
2. Select **Church → Connect to my church**. For a local test on the same PC, use **Use local service** only for an explicitly approved loopback HTTP test; never use it for remote credentials. Prefer **Use secure local service** with the operator's CA file. For a specifically approved private IPv4 address, enter the port, private address and CA, then choose **Select private HTTPS endpoint**. A private address does not establish trust.
3. Confirm the displayed destination before entering the account details. Sign in only if it matches the operator's approved endpoint; if the certificate or destination is wrong, stop and contact the operator. Do not bypass TLS validation. A local account is not a public hosted identity.
4. Choose **Refresh memberships** to select an authorized church. For a new invitation, enter the church ID and token privately, choose **Preview invitation**, and review the church, role and expiry before selecting **Accept invitation** or **Decline invitation**. Do not accept an unexpected church or role. Pause if the build does not show the expected controls.
5. For an accepted pilot, view the sample shared reading, devotionals, announcements and service entries only when the matching service supplies them. Use disposable accounts and fictional entries until live-data onboarding has been approved.

## Stay in control of privacy

- Local personal journal and notes stay on the device; signing in, restarting, selecting a church or opening a preview does not upload them. Church membership and hosted BibleDesk identity are separate.
- Private sync uses explicitly reviewed, collection-scoped edits in fictional tests; real enrollment, remote journal synchronization and hosted storage recovery are not public or approved. Do not enter actual prayer requests, pastoral records, names, contact lists or private documents into a pilot.
- On a shared machine, save or discard drafts, then choose **Sign out**. **Sign out all devices** needs confirmation. **Disconnect locally** removes the local connection but does not guarantee server-side session revocation; the server session expires separately. If disconnecting from a suspected unsafe service, contact the operator through a known channel.
- The CA selection is session-only. Never import an unfamiliar certificate into operating-system trust to make a connection work.
- **Help → Feedback** prepares a draft; review and remove sensitive data before sending from your own mail application. Copying the preview or opening the mail application is not proof of delivery. Public issue sharing is optional and requires separate review.

## Before inviting real users

The private tests establish bounded synthetic behavior only. Public installer/update promotion, authorized translation distribution, durable protected server data, verified identity and revocation, remote TLS configuration, and physical phone/tablet/TV and accessibility acceptance remain separate gates. See [TODO.md](TODO.md). Do not advertise V2 as generally available until those boundaries have been assessed and the exact release approved.

If you are uncertain, continue using **Read** offline. For a failed or unavailable service, do not invent an alternate endpoint; report the version and a non-sensitive error summary.
