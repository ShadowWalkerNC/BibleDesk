# Local study documents

On the reading page choose **Documents** and **New document**. Use **Sermon**, **Study guide** or **Journal / topic** and give the document a title. Switch among Outline, Manuscript and Questions and application to edit plain text. Each document has a stable local number. Search covers its type, title, sections, quotations and citations.

Select a verse in the reader beside the editor. On compact screens, choose **Read Scripture**, select the verse, then return to **Document workspace**; the draft stays intact. **Insert passage** adds that verse to Scripture. Enter an ending verse first for an inclusive range of up to 200 verses within the chapter. Every numbered verse must exist in the selected bundled ASV or WEB edition. Each quotation is a snapshot with its reference, edition and numbered text. Expand Scripture to review or remove a quotation. The app makes no cross-translation substitutions. Imported editions have no verified quotation rights and cannot supply text here.

Choose **Save document** before returning to the list. **Discard edits and list** drops only unsaved changes. **Export text** writes the current draft, including its Scripture section, to a unique UTF-8 text file in Document exports beside the reading journal. The confirmation stays short; **Copy export path** copies the exact local file path, also shown on hover. Exports are unencrypted, and exporting does not save edits into the collection.

The local JSON sidecar reading.state.documents.json starts at version 1. A missing file means an empty list. No notes, tags or bookmarks are migrated. Invalid or unsupported collections block writing. The reader checks for changes before replacing the collection with a synchronized temporary file. Use one writer. This is not a multi-process lock or a backup system.

The editor currently supports manual saving, plain text, fixed sections and same-chapter ranges. It has no rich formatting, autosave, cross-chapter insertion, printing or synchronization.

## Start a study from the selected verse (source after v10)

In Study workspace > Study context, choose Start study guide with selected verse, or Add selected verse to current document draft when a draft exists. This opens the existing editor, with one exact public-domain ASV or WEB quotation and its edition citation. A pre-existing draft keeps its title, type and writing. The same exact quotation is not repeated by this action; no private note, historical evidence, cross reference, or Hebrew/Greek interpretation is copied automatically. Review the draft and explicitly Save document or Export text. Other editions cannot be inserted by this shortcut.

The local native-reader DocumentRepository now owns v1 document identity and the bounded exact snapshot write. The stored filename and version remain unchanged and existing backups still include the shelf. A failed or stale write keeps the current draft for review. The document export remains an explicit local action; it is not a share or publication.
