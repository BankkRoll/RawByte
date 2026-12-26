---
title: Decoder
description: Decode and encode values step by step, save chains of transforms, compare two values, and check how random a token is.
section: Workbench
order: 2
group: Test by hand
---

The Decoder turns a value into a readable form, and back, one step at a time. Use it for tokens, cookies, encoded parameters and signatures.

## Decode a value

1. Select a value in any message and choose **Decode**, or open the Decoder and paste it.
2. Choose one of the suggested formats. Nothing is applied until you do.
3. Choose **Add transform** for the next step. You see the result of each one.
4. To encode it again, change the value if you want, and swap input and output.

:::figure decoder

One step decodes the value, and the next one is a suggestion. Sample data.

:::

[Transforms](/docs/reference/transforms/) lists everything that you can use as a step.

A suggestion is a guess, because one value can fit several formats. Each has low, medium or high confidence. For `1766664000`, Rawbyte suggests a Unix time first, and then hexadecimal and Base64.

## Chains

A chain is a list of transforms. Each step gets the output of the one before, and you see every result in between. If a step fails, the error names it and the earlier results stay.

You can write the same chain inside a request. Here `search` is `a b&c`, `name` is `Ada Lovelace` and `user.id` is `42`:

| Template                              | Result                                                             |
| ------------------------------------- | ------------------------------------------------------------------ |
| `{{search \| url}}`                   | `a%20b%26c`                                                        |
| `{{search \| url \| base64}}`         | `YSUyMGIlMjZj`                                                     |
| `{{name \| base64 \| base64_decode}}` | `Ada Lovelace`                                                     |
| `{{user.id \| sha256}}`               | `73475cb40a568e8da8a045ced110137e159f890ac4da883b6b17dc651b3a8049` |

## Saved chains

Choose **Save chain** to use a chain again in Replay, Fuzz or a flow. It is stored as JSON:

```json chain
{
  "version": 1,
  "steps": [
    { "transform": "url_encode" },
    {
      "transform": "hmac_sha256",
      "params": { "key": { "variable": "api.key" }, "format": "base64" }
    }
  ]
}
```

A key is always the name of a stored secret. Rawbyte refuses the key itself, so you can share a saved chain without leaking it.

A flow keeps using the version that it was made with, even if you change the chain later.

## Strict and lenient

Decoders are strict by default and refuse broken input, because a silent correction could hide the reason for a problem.

The Base64, Base32 and URL decoders have a `lenient` option. It accepts common flaws such as white space, wrong padding or a stray `%`.

## Old and dangerous algorithms

MD5, SHA-1 and AES in ECB mode are included, because you will meet them. They are marked as legacy. Use them to analyze a system, not to protect one.

## Compare two values

Compare them as text, as bytes or by structure. The structure view ignores the order of fields in JSON, which a text comparison would report as a change.

## Analyze tokens

A session token has to be unpredictable. The token view helps you to judge that:

1. Choose the request that returns a token, and where the token is.
2. Set how many samples to collect, or import a list. Collecting counts against the budget of the scope.
3. Read the report. It shows how random the tokens are, which parts repeat, and which positions can be predicted.

The report states the sample size and how certain it is. A small sample cannot prove that a token is safe, and Rawbyte then says so.

## When something goes wrong

| What you see               | What to do                                                                                          |
| -------------------------- | --------------------------------------------------------------------------------------------------- |
| A step fails               | The error names the step and the position. Try the `lenient` option if the input is slightly broken |
| The result is not readable | The value may be encrypted or random. Look at it in hex                                             |
| A step shows a warning     | It loses information, so you cannot return to the exact input                                       |
