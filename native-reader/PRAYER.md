# Prayer Atlas

Select a verse in the reader, then open **Prayer Atlas** and **New request**. Give the request a name, select Personal, Family, Community or Country / mission, and optionally enter a region and request details. **Attach** adds the selected reference and edition only if you choose it. To change the reference later, select another verse before reopening the request.

Write a journal update and choose **Save request**. Each save records its UTC date, time and status. Open a request by name to edit it, mark it Answered or return it to Active. Earlier journal updates and saved statuses remain visible newest first. Earlier versions of the editable request description are not archived.

The list groups requests by typed region or country. Search covers request text, region, category, verse reference, dates and journal entries. Combine it with status and category filters. Saving clears the filters. Return to reading closes the private workspace.

The local reading.state.prayers.json file uses version 1 and stays separate from notes, tags and documents. The app opens it only on entering Prayer Atlas. The file is plain text and anyone with access to the profile can read it. BibleDesk does not export, sync, share, geocode or include requests in general search. Use one writer. If the file changes on disk or cannot be read, saving is blocked. Interactive mapping remains future work.

## Linked scripture and durable prayer history (source after v9)

Open an existing saved request and choose Open linked verse. BibleDesk returns to the exact available verse in its original edition. Unsaved changes must first be saved or discarded. If the verse or its edition is not available, the link stays disabled. Switch to the original edition and reopen the request. The app does not guess a replacement.

The existing version 1 prayer JSON remains in the same profile location and backup member. The typed local PrayerRepository owns edit history, filtering, and durable save. A caller cannot remove earlier entries by changing a draft. A same-length external file edit or unsupported version is detected before replacement; your draft is retained for recovery. The file remains private and unencrypted. Maximum file size is 32 MiB; at most 10,000 requests and 10,000 history entries per request. This is local-only and does not protect against processes ignoring the profile lock or forced interruption. No map, cloud account or sharing service is enabled.

The UI-independent PrayerRepository now lives in the shared native-reader Rust library under the opt-in local-study-json feature. Default CLI builds remain dependency-free. Desktop and future authorized local adapters can use the same typed domain; the current loopback web reader does not open or expose the private repository.
