---
title: Transforms
description: Every transform in Rawbyte with its stable name, parameters, defaults and the transform that reverses it.
section: Reference
order: 4
---

A transform changes a value in one step. Use it in the [Decoder](/docs/workbench/decoder/), in [templates](/docs/reference/variables/), and for payloads in [Fuzz](/docs/workbench/fuzz/).

## Examples

A round trip gives the same text back:

| Template                                 | Result |
| ---------------------------------------- | ------ |
| `{{user.id \| base64}}`                  | `NDI=` |
| `{{user.id \| base64 \| base64_decode}}` | `42`   |

## All transforms

The tables are generated from the registry in the source code.

:::facts

- **Name** Is stable, and saved chains use it. The shorter names after "also" mean the same
- **Parameters** Can be given by position, in this order, or by name
- **Undone by** Names the reverse transform. "Roughly" means that the meaning comes back, but perhaps not the same bytes. JSON can be spaced differently, for example
- **Legacy** Marks algorithms that are broken. They are included for the analysis of existing systems

:::

:::filter transforms

### Encoding

| Name                                               | What it does                                            | Parameters                                                                            | Undone by                          |
| -------------------------------------------------- | ------------------------------------------------------- | ------------------------------------------------------------------------------------- | ---------------------------------- |
| `base32_decode`                                    | Decode Base32                                           | `lenient` (on or off), default off                                                    | `base32_encode`, roughly           |
| `base32_encode`, also `base32`                     | Encode as Base32                                        | `padding` (on or off), default on                                                     | `base32_decode`                    |
| `base64_decode`                                    | Decode Base64                                           | `lenient` (on or off), default off                                                    | `base64_encode`, roughly           |
| `base64_encode`, also `base64`                     | Encode as Base64                                        | `padding` (on or off), default on                                                     | `base64_decode`                    |
| `base64url_decode`                                 | Decode Base64 with the URL-safe alphabet                | `lenient` (on or off), default off                                                    | `base64url_encode`, roughly        |
| `base64url_encode`, also `base64url`               | Encode as Base64 with the URL-safe alphabet             | `padding` (on or off), default off                                                    | `base64url_decode`                 |
| `binary_decode`                                    | Decode binary bytes separated by white space            | None                                                                                  | `binary_encode`, roughly           |
| `binary_encode`, also `binary`                     | Encode each byte as eight binary digits                 | `separator`, default a space                                                          | `binary_decode`                    |
| `double_url_decode`                                | Decode percent-encoding twice                           | None                                                                                  | `double_url_encode`, roughly       |
| `double_url_encode`, also `double_url`             | Percent-encode twice                                    | None                                                                                  | `double_url_decode`                |
| `hex_decode`                                       | Decode hexadecimal digits, with or without separators   | None                                                                                  | `hex_encode`, roughly              |
| `hex_encode`, also `hex`                           | Encode as hexadecimal digits                            | `uppercase` (on or off), default off; `separator`, default empty                      | `hex_decode`                       |
| `html_decode`                                      | Decode HTML character references as a browser does      | `attribute` (on or off), default off                                                  | `html_encode`, roughly             |
| `html_encode`, also `html`                         | Escape for HTML                                         | `style` (`special`, `decimal`, `hex`), default `special`                              | `html_decode`                      |
| `json_escape`                                      | Escape for the inside of a JSON string                  | None                                                                                  | `json_unescape`                    |
| `json_unescape`                                    | Decode the inside of a JSON string                      | None                                                                                  | `json_escape`, roughly             |
| `octal_decode`                                     | Decode octal bytes separated by white space             | None                                                                                  | `octal_encode`, roughly            |
| `octal_encode`, also `octal`                       | Encode each byte as three octal digits                  | `separator`, default a space                                                          | `octal_decode`                     |
| `punycode_decode`                                  | Decode the xn-- labels of a host name                   | None                                                                                  | `punycode_encode`, roughly         |
| `punycode_encode`, also `punycode`                 | Write the labels of a host name in ASCII                | None                                                                                  | `punycode_decode`                  |
| `quoted_printable_decode`                          | Decode quoted-printable                                 | None                                                                                  | `quoted_printable_encode`, roughly |
| `quoted_printable_encode`, also `quoted_printable` | Encode as quoted-printable, keeping line breaks as data | None                                                                                  | `quoted_printable_decode`          |
| `unicode_escape`, also `unicode`                   | Write characters as Unicode escapes                     | `style` (`js`, `braces`, `percent`), default `js`; `all` (on or off), default off     | `unicode_unescape`                 |
| `unicode_unescape`                                 | Decode Unicode escapes and keep everything else         | `style` (`js`, `braces`, `percent`), default `js`                                     | `unicode_escape`, roughly          |
| `url_decode`                                       | Decode percent-encoding                                 | `plus` (on or off), default off; `lenient` (on or off), default off                   | `url_encode`, roughly              |
| `url_encode`, also `url`                           | Percent-encode for a URL                                | `characters` (`reserved`, `all`), default `reserved`; `plus` (on or off), default off | `url_decode`                       |

### Compression

| Name                                 | What it does                                                    | Parameters                    | Undone by                   |
| ------------------------------------ | --------------------------------------------------------------- | ----------------------------- | --------------------------- |
| `brotli_compress`, also `brotli`     | Compress with Brotli                                            | `level` (number), default `5` | `brotli_decompress`         |
| `brotli_decompress`                  | Decompress Brotli                                               | None                          | `brotli_compress`, roughly  |
| `deflate_compress`, also `deflate`   | Compress with raw deflate                                       | `level` (number), default `6` | `deflate_decompress`        |
| `deflate_decompress`, also `inflate` | Decompress raw deflate                                          | None                          | `deflate_compress`, roughly |
| `gzip_compress`, also `gzip`         | Compress with gzip                                              | `level` (number), default `6` | `gzip_decompress`           |
| `gzip_decompress`, also `gunzip`     | Decompress gzip, including joined members                       | None                          | `gzip_compress`, roughly    |
| `zlib_compress`, also `zlib`         | Compress with deflate in a zlib wrapper, as HTTP `deflate` does | `level` (number), default `6` | `zlib_decompress`           |
| `zlib_decompress`                    | Decompress deflate in a zlib wrapper                            | None                          | `zlib_compress`, roughly    |
| `zstd_compress`, also `zstd`         | Compress with Zstandard                                         | None                          | `zstd_decompress`           |
| `zstd_decompress`, also `unzstd`     | Decompress Zstandard, including joined frames                   | None                          | `zstd_compress`, roughly    |

### Hashes, codes and signatures

| Name             | What it does                                                                                   | Parameters                                                                                                                                                                                                           | Undone by |
| ---------------- | ---------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------- |
| `blake2b`        | BLAKE2b hash of 64 bytes                                                                       | `format` (`hex`, `base64`, `raw`), default `hex`                                                                                                                                                                     | Nothing   |
| `blake2s`        | BLAKE2s hash of 32 bytes                                                                       | `format` (`hex`, `base64`, `raw`), default `hex`                                                                                                                                                                     | Nothing   |
| `blake3`         | BLAKE3 hash of 32 bytes                                                                        | `format` (`hex`, `base64`, `raw`), default `hex`                                                                                                                                                                     | Nothing   |
| `ecdsa_sign`     | Sign with ECDSA                                                                                | `key` (name of a secret), required; `curve` (`p256`, `p384`), default `p256`; `encoding` (`der`, `fixed`), default `der`; `format` (`hex`, `base64`, `raw`), default `hex`                                           | Nothing   |
| `ecdsa_verify`   | Answers `valid` or `invalid`                                                                   | `public_key`, required; `signature`, required; `curve` (`p256`, `p384`), default `p256`; `encoding` (`der`, `fixed`), default `der`                                                                                  | Nothing   |
| `ed25519_sign`   | Sign with Ed25519                                                                              | `key` (name of a secret), required; `format` (`hex`, `base64`, `raw`), default `hex`                                                                                                                                 | Nothing   |
| `ed25519_verify` | Answers `valid` or `invalid`                                                                   | `public_key`, required; `signature`, required                                                                                                                                                                        | Nothing   |
| `hmac_md5`       | HMAC with MD5. Legacy: MD5 is broken. Use HMAC with SHA-256.                                   | `key` (name of a secret), required; `key_format` (`raw`, `hex`, `base64`), default `raw`; `format` (`hex`, `base64`, `raw`), default `hex`                                                                           | Nothing   |
| `hmac_sha1`      | HMAC with SHA-1. Legacy: SHA-1 is broken. Use HMAC with SHA-256.                               | `key` (name of a secret), required; `key_format` (`raw`, `hex`, `base64`), default `raw`; `format` (`hex`, `base64`, `raw`), default `hex`                                                                           | Nothing   |
| `hmac_sha256`    | HMAC with SHA-256                                                                              | `key` (name of a secret), required; `key_format` (`raw`, `hex`, `base64`), default `raw`; `format` (`hex`, `base64`, `raw`), default `hex`                                                                           | Nothing   |
| `hmac_sha384`    | HMAC with SHA-384                                                                              | `key` (name of a secret), required; `key_format` (`raw`, `hex`, `base64`), default `raw`; `format` (`hex`, `base64`, `raw`), default `hex`                                                                           | Nothing   |
| `hmac_sha512`    | HMAC with SHA-512                                                                              | `key` (name of a secret), required; `key_format` (`raw`, `hex`, `base64`), default `raw`; `format` (`hex`, `base64`, `raw`), default `hex`                                                                           | Nothing   |
| `md5`            | MD5 hash. Legacy: Collisions are easy to make. Use it only to analyze systems that still do.   | `format` (`hex`, `base64`, `raw`), default `hex`                                                                                                                                                                     | Nothing   |
| `rsa_sign`       | Sign with RSA                                                                                  | `key` (name of a secret), required; `algorithm` (`pkcs1_sha256`, `pkcs1_sha384`, `pkcs1_sha512`, `pss_sha256`, `pss_sha384`, `pss_sha512`), default `pkcs1_sha256`; `format` (`hex`, `base64`, `raw`), default `hex` | Nothing   |
| `rsa_verify`     | Answers `valid` or `invalid`                                                                   | `public_key`, required; `signature`, required; `algorithm` (`pkcs1_sha256`, `pkcs1_sha384`, `pkcs1_sha512`, `pss_sha256`, `pss_sha384`, `pss_sha512`), default `pkcs1_sha256`                                        | Nothing   |
| `sha1`           | SHA-1 hash. Legacy: Collisions are easy to make. Use it only to analyze systems that still do. | `format` (`hex`, `base64`, `raw`), default `hex`                                                                                                                                                                     | Nothing   |
| `sha224`         | SHA-224 hash                                                                                   | `format` (`hex`, `base64`, `raw`), default `hex`                                                                                                                                                                     | Nothing   |
| `sha256`         | SHA-256 hash                                                                                   | `format` (`hex`, `base64`, `raw`), default `hex`                                                                                                                                                                     | Nothing   |
| `sha384`         | SHA-384 hash                                                                                   | `format` (`hex`, `base64`, `raw`), default `hex`                                                                                                                                                                     | Nothing   |
| `sha3_224`       | SHA3-224 hash                                                                                  | `format` (`hex`, `base64`, `raw`), default `hex`                                                                                                                                                                     | Nothing   |
| `sha3_256`       | SHA3-256 hash                                                                                  | `format` (`hex`, `base64`, `raw`), default `hex`                                                                                                                                                                     | Nothing   |
| `sha3_384`       | SHA3-384 hash                                                                                  | `format` (`hex`, `base64`, `raw`), default `hex`                                                                                                                                                                     | Nothing   |
| `sha3_512`       | SHA3-512 hash                                                                                  | `format` (`hex`, `base64`, `raw`), default `hex`                                                                                                                                                                     | Nothing   |
| `sha512`         | SHA-512 hash                                                                                   | `format` (`hex`, `base64`, `raw`), default `hex`                                                                                                                                                                     | Nothing   |
| `sha512_256`     | SHA-512/256 hash                                                                               | `format` (`hex`, `base64`, `raw`), default `hex`                                                                                                                                                                     | Nothing   |

### Encryption

| Name                        | What it does                                                                                                   | Parameters                                                                                                                                             | Undone by                   |
| --------------------------- | -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------- |
| `aes_cbc_decrypt`           | Decrypt AES in CBC mode                                                                                        | `key` (name of a secret), required; `key_format` (`raw`, `hex`, `base64`), default `raw`; `iv`, required; `padding` (`pkcs7`, `none`), default `pkcs7` | `aes_cbc_encrypt`           |
| `aes_cbc_encrypt`           | Encrypt with AES in CBC mode                                                                                   | `key` (name of a secret), required; `key_format` (`raw`, `hex`, `base64`), default `raw`; `iv`, required; `padding` (`pkcs7`, `none`), default `pkcs7` | `aes_cbc_decrypt`           |
| `aes_ctr_decrypt`           | Decrypt AES in CTR mode                                                                                        | `key` (name of a secret), required; `key_format` (`raw`, `hex`, `base64`), default `raw`; `iv`, required                                               | `aes_ctr_encrypt`           |
| `aes_ctr_encrypt`           | Encrypt with AES in CTR mode                                                                                   | `key` (name of a secret), required; `key_format` (`raw`, `hex`, `base64`), default `raw`; `iv`, required                                               | `aes_ctr_decrypt`           |
| `aes_ecb_decrypt`           | Decrypt AES in ECB mode. Legacy: Equal blocks stay visible. Use it only to analyze systems that still do.      | `key` (name of a secret), required; `key_format` (`raw`, `hex`, `base64`), default `raw`; `padding` (`pkcs7`, `none`), default `pkcs7`                 | `aes_ecb_encrypt`           |
| `aes_ecb_encrypt`           | Encrypt with AES in ECB mode. Legacy: Equal blocks stay visible. Use it only to analyze systems that still do. | `key` (name of a secret), required; `key_format` (`raw`, `hex`, `base64`), default `raw`; `padding` (`pkcs7`, `none`), default `pkcs7`                 | `aes_ecb_decrypt`           |
| `aes_gcm_decrypt`           | Check the tag and decrypt AES in GCM mode                                                                      | `key` (name of a secret), required; `key_format` (`raw`, `hex`, `base64`), default `raw`; `nonce`, required; `associated`, default empty               | `aes_gcm_encrypt`           |
| `aes_gcm_encrypt`           | Encrypt with AES in GCM mode and append the 16-byte tag                                                        | `key` (name of a secret), required; `key_format` (`raw`, `hex`, `base64`), default `raw`; `nonce`, required; `associated`, default empty               | `aes_gcm_decrypt`           |
| `chacha20_decrypt`          | Decrypt ChaCha20 without a tag                                                                                 | `key` (name of a secret), required; `key_format` (`raw`, `hex`, `base64`), default `raw`; `nonce`, required                                            | `chacha20_encrypt`          |
| `chacha20_encrypt`          | Encrypt with ChaCha20 without a tag                                                                            | `key` (name of a secret), required; `key_format` (`raw`, `hex`, `base64`), default `raw`; `nonce`, required                                            | `chacha20_decrypt`          |
| `chacha20_poly1305_decrypt` | Check the tag and decrypt ChaCha20-Poly1305                                                                    | `key` (name of a secret), required; `key_format` (`raw`, `hex`, `base64`), default `raw`; `nonce`, required; `associated`, default empty               | `chacha20_poly1305_encrypt` |
| `chacha20_poly1305_encrypt` | Encrypt with ChaCha20-Poly1305 and append the 16-byte tag                                                      | `key` (name of a secret), required; `key_format` (`raw`, `hex`, `base64`), default `raw`; `nonce`, required; `associated`, default empty               | `chacha20_poly1305_decrypt` |

### Structured data

| Name                       | What it does                                                                 | Parameters                                                                                                                                                                                             | Undone by                       |
| -------------------------- | ---------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------- |
| `cbor_decode`              | Show CBOR as JSON                                                            | None                                                                                                                                                                                                   | `cbor_encode`, roughly          |
| `cbor_encode`              | Write JSON as CBOR                                                           | None                                                                                                                                                                                                   | `cbor_decode`, roughly          |
| `csv_to_json`              | Convert CSV to JSON                                                          | `delimiter`, default `,`; `header` (on or off), default off                                                                                                                                            | `json_to_csv`, roughly          |
| `json_format`, also `json` | Indent JSON without changing any value                                       | `indent` (number), default `2`                                                                                                                                                                         | `json_minify`, roughly          |
| `json_minify`              | Remove white space from JSON without changing any value                      | None                                                                                                                                                                                                   | `json_format`, roughly          |
| `json_to_csv`              | Convert a JSON list of rows to CSV                                           | `delimiter`, default `,`                                                                                                                                                                               | `csv_to_json`, roughly          |
| `json_to_yaml`             | Convert JSON to YAML, with all text in quotes                                | None                                                                                                                                                                                                   | `yaml_to_json`, roughly         |
| `jwt_decode`, also `jwt`   | Show the header and payload of a token without checking its signature        | None                                                                                                                                                                                                   | Nothing                         |
| `jwt_sign`                 | Make a signed token from a payload                                           | `key` (name of a secret), required; `algorithm` (`HS256`, `HS384`, `HS512`, `RS256`, `RS384`, `RS512`, `PS256`, `PS384`, `PS512`, `ES256`, `ES384`, `EdDSA`), default `HS256`; `header`, default empty | Nothing                         |
| `jwt_verify`               | Answers `valid` or `invalid` for the signature. Dates are not checked        | `key` (name of a secret), required; `algorithm` (`HS256`, `HS384`, `HS512`, `RS256`, `RS384`, `RS512`, `PS256`, `PS384`, `PS512`, `ES256`, `ES384`, `EdDSA`), default `HS256`                          | Nothing                         |
| `msgpack_decode`           | Show MessagePack as JSON                                                     | None                                                                                                                                                                                                   | `msgpack_encode`, roughly       |
| `msgpack_encode`           | Write JSON as MessagePack                                                    | None                                                                                                                                                                                                   | `msgpack_decode`, roughly       |
| `protobuf_decode`          | Show the fields of a protobuf message as JSON                                | None                                                                                                                                                                                                   | `protobuf_encode`, roughly      |
| `protobuf_encode`          | Write a list of fields as a protobuf message                                 | None                                                                                                                                                                                                   | `protobuf_decode`, roughly      |
| `saml_redirect_decode`     | Base64 and inflate a SAML redirect message. URL-decode it first              | None                                                                                                                                                                                                   | `saml_redirect_encode`, roughly |
| `saml_redirect_encode`     | Deflate and Base64, as in a SAML redirect. URL-encode the result for a query | None                                                                                                                                                                                                   | `saml_redirect_decode`          |
| `xml_format`, also `xml`   | Indent XML. This breaks a signature inside it                                | `indent` (number), default `2`                                                                                                                                                                         | `xml_minify`, roughly           |
| `xml_minify`               | Remove white space between XML tags. This breaks a signature inside it       | None                                                                                                                                                                                                   | `xml_format`, roughly           |
| `yaml_to_json`             | Convert one YAML document to JSON                                            | None                                                                                                                                                                                                   | `json_to_yaml`, roughly         |

### Text

| Name                      | What it does                               | Parameters                                                                                   | Undone by        |
| ------------------------- | ------------------------------------------ | -------------------------------------------------------------------------------------------- | ---------------- |
| `join`                    | Join lines into one                        | `separator`, required                                                                        | `split`, roughly |
| `lowercase`, also `lower` | Make ASCII letters lowercase               | None                                                                                         | Nothing          |
| `pad`                     | Fill up to a length in bytes               | `length` (number), required; `with`, default a space; `side` (`start`, `end`), default `end` | Nothing          |
| `part`                    | Keep one part between separators           | `separator`, required; `index` (number), required                                            | Nothing          |
| `prefix`                  | Add text at the start                      | `text`, required                                                                             | Nothing          |
| `repeat`                  | Repeat the input                           | `count` (number), required                                                                   | Nothing          |
| `replace`                 | Replace every match of some text           | `find`, required; `with`, required                                                           | Nothing          |
| `reverse`                 | Reverse the order of the bytes             | None                                                                                         | `reverse`        |
| `reverse_text`            | Reverse the order of the characters        | None                                                                                         | `reverse_text`   |
| `slice`                   | Keep a range of bytes                      | `start` (number), default `0`; `end` (number), default no limit                              | Nothing          |
| `split`                   | Put each part on its own line              | `separator`, required                                                                        | `join`, roughly  |
| `suffix`                  | Add text at the end                        | `text`, required                                                                             | Nothing          |
| `swap_case`               | Swap uppercase and lowercase ASCII letters | None                                                                                         | `swap_case`      |
| `template`                | Put the input into a text at every {input} | `text`, required                                                                             | Nothing          |
| `trim`                    | Remove ASCII white space                   | `side` (`both`, `start`, `end`), default `both`                                              | Nothing          |
| `uppercase`, also `upper` | Make ASCII letters uppercase               | None                                                                                         | Nothing          |

### Time and identifiers

| Name                | What it does                                        | Parameters                                  | Undone by               |
| ------------------- | --------------------------------------------------- | ------------------------------------------- | ----------------------- |
| `iso_to_unix`       | Convert ISO 8601 time with a time zone to Unix time | `unit` (`s`, `ms`, `us`, `ns`), default `s` | `unix_to_iso`, roughly  |
| `objectid_inspect`  | Show the time and parts of a MongoDB ObjectId       | None                                        | Nothing                 |
| `snowflake_inspect` | Show the time and parts of a Snowflake identifier   | `epoch` (number), default `1288834974657`   | Nothing                 |
| `ulid_inspect`      | Show the time and random part of a ULID             | None                                        | Nothing                 |
| `ulid_to_uuid`      | Write a ULID as a UUID                              | None                                        | `uuid_to_ulid`, roughly |
| `unix_to_iso`       | Convert Unix time to ISO 8601 in UTC                | `unit` (`s`, `ms`, `us`, `ns`), default `s` | `iso_to_unix`, roughly  |
| `uuid_inspect`      | Show the version, variant and time of a UUID        | None                                        | Nothing                 |
| `uuid_to_ulid`      | Write a UUID as a ULID                              | None                                        | `ulid_to_uuid`, roughly |

:::

## Know before you use them

:::facts

- **`lenient`** Without it, the Base64 and Base32 decoders refuse input with white space, wrong padding or unused bits. `url_decode` with `lenient` keeps a `%` that no hexadecimal digits follow
- **Decompression** Stops when the output grows beyond the [limits](/docs/reference/limits/#transforms), so a small hostile file cannot fill the memory
- **Encryption** Does what you ask, including unsafe combinations such as a repeated nonce. This suits testing
- **`jwt_decode`** Only shows a token. It says nothing about whether the token is genuine
- **`jwt_verify`** Checks the signature but not the dates

:::

## Not included

- checking SAML signatures
- the curve Ed448
- AES in CFB, OFB or XTS mode, and RSA encryption
- deriving a key from a password

[Packs](/docs/packs/overview/) and [scripts](/docs/workbench/scripts/) can add transforms of their own.
