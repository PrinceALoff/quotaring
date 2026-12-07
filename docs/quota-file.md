# Quota file format

Any tool can feed QuotaRing by keeping a JSON file up to date, then you add it with **+ Add an account → Quota file**.

```json
{
  "ts": "2026-12-06T21:00:00Z",
  "plan": "Pro",
  "buckets": [
    { "label": "Weekly", "used_pct": 20, "resets_at": "2026-12-13T09:56:55Z" }
  ]
}
```

- `ts`: when the file was written (ISO 8601). An old file is shown as outdated.
- `plan`: free text shown under the account name.
- `buckets`: one entry per limit. `used_pct` is 0–100, `resets_at` is optional.

The statusline payload of Antigravity CLI (`quota` with `remaining_fraction`) is also understood.
