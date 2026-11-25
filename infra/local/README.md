# Local infrastructure

Each slot (a number from 0 to 9) is a complete, separate stack: Postgres, NATS with JetStream, a fake S3 (Adobe S3Mock) and a test mailbox (Mailpit). Slots share no port, database, bucket, queue or mailbox, so two sessions never fight over one database. Slots 8 and 9 are used by the automated Docker tests; use 0 to 7 by hand.

## Ports

All ports are bound to `127.0.0.1` only. Slot N adds N to every base port.

| Thing | Port |
|---|---|
| Postgres | `15432 + N` |
| NATS client | `14222 + N` |
| NATS monitoring (HTTP) | `18222 + N` |
| S3Mock (HTTP) | `19090 + N` |
| Mailpit SMTP | `11025 + N` |
| Mailpit web and API | `18025 + N` |

Names: Compose project `learn-ielts-sN`, databases `learn_ielts_sN` and `learn_ielts_sN_test`, buckets `learn-ielts-sN-uploads` and `learn-ielts-sN-test`.

## Commands

Run from the repository root. Python 3, standard library only.

```
python3 infra/local/slot.py up 0       # start slot 0, wait until ready, print the ports
python3 infra/local/slot.py status 0   # up/down per part; exit code 0 only if all are up
python3 infra/local/slot.py env 0      # KEY=value lines for the services (works with Docker off)
python3 infra/local/slot.py down 0     # stop the slot; data is kept
```

Exit codes: 0 ok, 1 failure (the message says what to do), 2 wrong usage.

`up` refuses to start when `/` has less than 5 GB free, or when one of the slot's six ports is already taken. In both cases nothing is started. Running `up` on a running slot changes nothing.

## What survives `down`

The Postgres, NATS and S3Mock data live in named Docker volumes (`learn-ielts-sN_pgdata`, `_natsdata`, `_s3data`) and survive `down`. Mailpit keeps mail inside its container only, so the mailbox is empty after `down`. Wiping a slot's data is a manual step: ask the owner first, there is no reset command.

## Notes

- Development credentials are fixed: user `learn_ielts`, password `learn_ielts_dev`. They are not secrets, because every port is loopback only. Never put a real key in these files.
- S3Mock does not check request signatures, so presigned-URL signing is not proven by this stack. The upload spike against real R2 must prove it.
- S3Mock has no `/actuator/health` in 5.2.3; readiness is `GET /` returning 200.
- The S3Mock container runs as root so it can write to a fresh volume.

## Tests

```
python3 -m unittest discover -s infra/local/tests -t .
```

Tests that start real stacks use slots 8 and 9 and are skipped only when Docker is absent.
