# Rawbyte project format 2

A project is one folder. Everything in it can be read with common tools: SQLite 3.43 or later, zstd and BLAKE3.

A published format never changes. A new layout gets a new number. Format 2 added the tables for saved chains and for Replay to those of format 1.

## The folder

| Path | What it holds |
| --- | --- |
| `rawbyte.json` | The manifest: kind, format, identity and name |
| `project.db` | The database. `project.db-wal` and `project.db-shm` beside it belong to it while the project is open |
| `project.lock` | An empty file that an engine locks while it uses the project |
| `bodies/` | One compressed file per distinct large message body. Small bodies are in the database |
| `temporary/` | Unfinished files. Emptied on every open |
| `snapshots/` | Copies of the database from earlier moments |
| `backups/` | Copies of the database made before a change of format |

To copy a project with another program, close it first, then copy the whole folder. Copying `project.db` without `project.db-wal` can lose the latest changes.

A project never contains links. An engine refuses to open one in which a file or folder above is a link.

## The manifest

UTF-8 JSON, at most 1 MiB:

```json
{
  "kind": "rawbyte-project",
  "format": 2,
  "id": "prj_019b56cbd1c07d50a4a1f0b7f3f6a001",
  "name": "Client A",
  "created": 1766664000000,
  "changed": 1766664000000
}
```

| Field | Meaning |
| --- | --- |
| `kind` | Always `rawbyte-project` |
| `format` | Format version, from 1. `kind` and `format` keep their place and meaning in every version |
| `id` | Stable identifier of the project |
| `name` | Name shown to people, 1 to 200 characters. The folder name may differ |
| `created`, `changed` | Times of creation and of the last change to the manifest |
| `archived` | Optional time of archiving. An archived project must not be changed |
| `migrating` | Optional name of a file in `backups/`. A format change was interrupted, and this copy must replace the database before anything else happens |

Fields that a program does not know must be kept when it writes the manifest. The manifest is always replaced as a whole: write a new file in `temporary/`, flush it, then rename it.

All times in the manifest and the database are milliseconds since 1970-01-01 UTC. Identifiers are a prefix, an underscore and 32 lowercase hexadecimal digits of a version 7 UUID.

## Versions

- A program that meets a higher `format` than it knows must not change anything in the folder.
- `project.db` repeats the format in `PRAGMA user_version`. `PRAGMA application_id` is `0x52425954`.
- The manifest is raised before the database changes, so its format is never lower than that of the database.
- A program checks that the tables, indexes and triggers are exactly those of the format. A project with an extra trigger or view, or without one of its own, is refused.

## Locking

One engine may use a project at a time. It opens `project.lock` and takes an exclusive lock on the whole file (`flock` on Unix, `LockFileEx` on Windows) without waiting. The system releases the lock when the process ends, so a file that is merely there means nothing.

## Bodies

Every distinct body is stored once and named by its hash: BLAKE3 with 256 bits over the uncompressed content. Its size decides where it is, so there is exactly one right place for each body:

| Uncompressed size | Place |
| --- | --- |
| 0 | Nowhere. An empty body is a body reference of NULL |
| 1 to 16,384 bytes | `content` in its row of the table `bodies` |
| 16,385 bytes and more | `bodies/<first two digits>/<hash>.zst`, with the hash in 64 lowercase hexadecimal digits |

`content` is one zstd frame when `is_compressed` is 1, and the plain content when it is 0. A file holds one or more zstd frames with a window of at most 8 MiB.

- A reader must stop when the content grows past the size that the database records, and must compare the hash at the end. This holds for both places.
- A file gets this name only after its content is complete and flushed. A name therefore promises complete content.
- Files and rows never change, except that a damaged one is replaced when the same body is stored again.
- A file or row that nothing refers to is a leftover and can be removed while the project is closed, provided that no database in `snapshots/` refers to it either.

## Messages

A captured message is a sequence of bytes. It is split at one place only, and the two parts joined give back exactly what was captured.

- **Head:** everything up to and including the first blank line. A blank line is a line feed that follows another line feed, with or without a carriage return between them. If none comes within the first 262,144 bytes, those bytes are the head. If the message ends earlier, all of it is the head.
- **Body:** everything after the head, still with its transfer and content encoding.

`completeness` says how much was stored:

| Value | Meaning |
| --- | --- |
| 0 | Every byte |
| 1 | A size limit was reached and later bytes were dropped |
| 2 | The connection or the capture ended too early |

`wire_size` counts the bytes that were seen, including dropped ones.

A large request is stored before its body has arrived. Until its exchange ends it consists of the head alone, with `completeness` 2 and a `wire_size` equal to the length of the head. Its row is then replaced once by one with the same head and the body. No other stored message changes.

Raw messages contain live sessions and passwords, because exact bytes are the purpose. Protect a project like a password store.

## The database

SQLite with write-ahead logging, foreign keys on and `synchronous = FULL`. The exact statements are in `src/schema.rs`. Except for the index tables and `activity`, every table has an identifier, `created`, `changed` and `actor`. `changed` grows with every change, even when the clock does not. `actor` is who made the last change: a JSON object with `kind` (`user`, `script`, `pack`, `agent` or `mcp_client`) and, where it applies, `name`, `run` or `client`. An actor read from a file is a claim, not a proof.

### `exchanges`

One row per request. `seq` gives the order of storage and is never used twice.

| Columns | Source |
| --- | --- |
| `id`, `created`, `changed`, `actor` | Bookkeeping |
| `started`, `duration_ms` | Time of the request, and time until the end of the response |
| `scheme`, `host`, `port`, `protocol`, `tls`, `ip` | The connection as the engine opened it. A `Host` header may differ |
| `process`, `device`, `source`, `identity`, `role`, `tenant`, `run`, `in_scope` | Who and what caused it |
| `redirected_from` | `id` of the exchange whose response redirected here, or NULL. That exchange may have been removed |
| `connection` | How the exchange was carried, see below, or NULL |
| `color` | Set by a person |
| `method`, `path`, `query`, `request_type`, `request_size`, `auth`, `grpc_method` | Computed from the request |
| `status`, `response_type`, `response_size`, `redirect` | Computed from the response |
| `host_key`, `method_key`, `path_key`, `response_type_key` | `host`, `method`, `path` and `response_type` after folding, as described under the search index. They exist for sorting and comparing |
| `title` | Computed from an HTML response when the exchange is indexed |

`connection` is a JSON object of at most 32768 bytes. No query uses it. A missing field means that nobody recorded the fact, never "no".

| Field | Meaning |
| --- | --- |
| `is_reused` | Whether an earlier request had already used the connection |
| `timings` | Object with `connected`, `secured`, `first_sent`, `last_sent`, `first_received` and `finished`: milliseconds from `started` to each step |
| `outcome` | How it ended: `complete`, `interrupted`, `dropped` or `failed` |
| `failure` | Why it failed, as text |
| `interim` | Status of each interim response, such as 103. Their heads are not stored |
| `trailers` | Trailers of an HTTP/2 response, as a list of name and value. Those of HTTP/1.1 are in the body, where they were on the wire |
| `outside` | For browsing outside the scope: object with `reason`, `method` and `status`. The project holds no path, header or body of it, and the messages of such an exchange have only a size |
| `tls` | Object with `cipher`, `key_exchange`, `protocol` (agreed with the server, such as `h2`), `sent_name` (whether the handshake carried the server name) and `certificate`. The version is in the column `tls` |
| `tls.certificate` | Object with `subject`, `names` (hosts and addresses that it is for), `issuer`, `valid_from` and `valid_until` (milliseconds since 1970), `problems` and `accepted_by_choice` (whether a person accepts any certificate of this host). `problems` is a list of texts. An empty list means that the certificate was checked and nothing was wrong |

Each text in it has at most 256 bytes, `names`, `problems` and `interim` at most 16 entries each, and `trailers` at most 8. A longer text is cut and ends with `…`, and control characters are replaced by U+FFFD, because a server chooses what its certificate says.

Computed columns never replace the exact bytes and can be computed again from them. Bytes that are not valid UTF-8 appear in them as U+FFFD.

### `messages`

The exact messages. `side` is 0 for the request and 1 for the response, each as its author wrote it. If traffic was changed on its way, 2 is the request as it was sent and 3 the response as the client got it. Both are missing if nothing was changed. `head` holds the head, and `body` the hash of the body or NULL. `body_size` is the stored size. A trigger refuses every change of a row. Rows leave only together with their exchange.

HTTP/2 has no text form. Its head is written as one: `GET /path HTTP/2` or `HTTP/2 200`, then each field as `name: value` in its original order, including pseudo-headers that the first line does not show exactly (a missing one is `-` there), with CRLF after each line and an empty line at the end. A carriage return, line feed or zero byte inside a name or value is written as `\r`, `\n` or `\0`, because it could imitate the end of a line.

### `bodies`

One row per body that the project refers to, with its `hash` and uncompressed `size`. `content` and `is_compressed` are described above. For a body in a file, `content` is NULL. The database refuses a row whose size and place do not fit.

### `streams` and `stream_messages`

A stream holds the ordered messages of one connection, such as a WebSocket. `position` counts from 1 without gaps. `direction` is 0 for sent and 1 for received. A message up to 16 KiB is stored in `content`, a longer one as a body named in `body`. A trigger refuses every change of a message. A stream leaves with the exchange that opened it.

### `labels`

Any number of values per exchange. `field` is `tag`, `comment`, `collection`, `rule`, `check`, `finding` or `coverage`, or `graphql.operation`, which is computed.

### `evidence`

Pinned exchanges. The database refuses to delete an exchange while a row here refers to it. `content_hash` is a BLAKE3 hash over the request, then the response, and then, if at least one of them exists, the sent request and the delivered response. A missing message adds one zero byte. A present one adds: a byte 1, the length of the head as 8 bytes, the head, then a byte 1 and the body hash or a zero byte, then `wire_size` as 8 bytes. Numbers are little-endian. A request that was pinned before its response arrived has the hash of a missing response, and one that was pinned before its body arrived has the hash of its head alone.

### `removed`

One row per exchange or stream that a cleanup removed, with the reason. Links to it can then explain what happened.

### `activity`

The record of actions. `body` is the full entry as text, `hash` covers it together with `previous`, and `previous` is the hash of the entry before it. `sequence` counts from 1 without gaps for each `project`. A duplicated project keeps the finished record of its original and starts one of its own.

Triggers refuse every change, removal and gap. They stop mistakes and the program itself, not a person with a database editor. The chain of hashes reveals a changed entry, and only a copy of the last hash kept elsewhere reveals a removed end.

### `index_queue`, `search`, `stream_queue` and `stream_search`

The search index. These tables can be rebuilt from the rest at any time.

`index_queue` lists exchanges that are new or have changed since they were indexed. `search` is an FTS5 table without content, with the trigram tokenizer. Its row number is `exchanges.seq`. The text is folded to lower case one character at a time, with invalid bytes as U+FFFD and zero characters as spaces:

| Column | Text |
| --- | --- |
| `request_head`, `response_head` | The start line, then each header as `name: value` on its own line |
| `request_body`, `response_body` | The first 1 MiB of the body after its encodings are removed. Empty for an image, audio, video or font type with a zero byte in its first 1024 bytes |
| `parameters` | Query and form parameters after decoding, then cookies, each as `name=value` on its own line |
| `notes` | Host, title and labels, each on its own line |

`stream_queue` and `stream_search` do the same for stream messages. The row number is `stream_messages.id`, and the only column, `content`, holds the first 1 MiB of the message, folded in the same way. Messages never change, so each one is in the queue once. This table stores which rows hold a piece, but not where (`detail = none`).

The index only narrows a search. Every hit must be checked against the exchange or message, and everything in the queue must be checked too.

### `chains` and `chain_versions`

Saved transform chains. Each time a person saves a chain, a row with the next `version` is added, and earlier ones stay. `steps` is a JSON list of `transform`, `params` and `on`. `on` is false for a step that is kept but switched off. A key is never part of it. A trigger refuses every change of a saved version.

### `replay_groups`, `replay_tabs`, `replay_branches` and `replay_versions`

The requests that a person edits and sends again. A row of `replay_tabs` is one request with its place in the list, its name and color, and the `draft`, which is JSON. `method`, `host` and `path` repeat what the list shows. `revision` rises with each saved draft, so that a late one cannot overwrite a newer one. `base` is the version that the draft started from.

A row of `replay_versions` is one send: the `draft` as it was before variables were filled in, and in `result` the exchanges that it led to, as JSON. `number` counts from 1 in each request, and `parent` is the version that was changed to get this one. A second version with the same parent starts a branch. A trigger refuses every change except of the name. An exchange that a cleanup removed can still be named in `result`.

## Snapshots

`snapshots/<time>.db` is a complete copy of the database at one moment. `<time>.json` beside it holds the `label`, and the `actor` as text in the form that the database uses. Small bodies are part of the copy. Body files are shared with the project, so a file must stay as long as a snapshot refers to it.

## Changing the format

1. Copy the database into `backups/` and flush the copy.
2. Write the new `format` and the name of the copy, as `migrating`, into the manifest.
3. Change the database in one transaction. Before the commit, compare the layout with the new format and check every reference.
4. Check the integrity of the file, then remove `migrating` from the manifest.

When a step fails, or `migrating` is present on opening, the copy replaces the database, without its old `-wal` and `-shm` files.

`samples/format-1` holds a small project of format 1. Every later version must open it without losing anything.
