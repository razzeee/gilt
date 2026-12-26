# Measured pilot protocol (recorded before running)

Purpose: answer the previously unmeasurable token-use question on the **same**
three repair tasks. This is an instrumentation pilot, not a harder-task evaluation
and not evidence of general productivity. Keep the earlier text-only evidence.

- Fixed model: `openai/gpt-6-astra`, `medium`.
- Three original defective tasks; two repetitions, examples/proof feedback.
- Maximum three proposals, 90 seconds per proposal including transport.
- Fresh one-step sessions; deny every tool; controller supplies prior responses.
- Final hidden modular proof and trusted baseline determine success.
- Retain input, output, reasoning, cache-read and cache-write components exactly
  as reported. Do not sum components until overlap semantics are established.
- Reject missing usage, extra assistant steps, model mismatch, tools and API errors
  as infrastructure failures, not failed repairs. Report incomplete runs explicitly.
- Zero harness-reported cost does not establish zero provider billing.
- Report all attempts and all tasks, with alternating condition order. No dropping
  trials or adding repetitions based on whether the results look favorable.
- First-proposal success in both arms is a ceiling effect. Token differences then
  describe the cost of these prompts/answers, not a demonstrated repair advantage.

The session transport adds a common system prompt and may include configured
OpenCode instruction overhead. It is a new experiment, not recovered usage for the
earlier stateless runs. Cache components and timing must remain separately visible.
