# Grammar content

Original lessons of the grammar map, written by AI and reviewed by a different AI model.

| Path | Content |
|---|---|
| `error-codes.json` | The closed list of error codes. Issued codes are never removed |
| `topic-map.json` | The 60 topics: titles, error codes, prerequisites |
| `topics/<code>.json` | One lesson, written by `writing-guide.md` |
| `reviews/<code>-v<n>.json` | What was reviewed (a hash per part), the findings and their outcome |
| `review-rubric.md` | What the reviewer checks |
| `tools/` | `check_content.py`, `review.py`, `render.py` and their tests |

## Three steps for a lesson
1. Write it by the guide and pass the format check:

       cargo run -q -p learning --bin learning-grammar -- check content/grammar

2. Have it reviewed. Build a folder in an empty directory, give only that folder to a reviewer that did not
   write the lesson, then judge every finding in a copy of its JSON: add `"outcome": "fixed"` or
   `"outcome": "rejected"` with a `"reason"` (and fix the real file).

       python3 content/grammar/tools/review.py folder content/grammar <empty dir> GR-1-01 GR-1-02
       python3 content/grammar/tools/review.py record content/grammar <same dir> <judged.json>

3. Check the rules and the records:

       python3 content/grammar/tools/check_content.py content/grammar

   It also asks a lesson of level 2, 3 or 4 for at least 4 `fix_error` and 4 `reorder`, so both games have a
   round. It asks a typed answer with a percentage to be listed as `%`, `per cent` and `percent`, and refuses
   a wrong option or a `fix_error` text that would be graded as an accepted answer.
   It refuses a typed answer whose `has`, `had` or `would` would be graded wrongly, and a `reorder` answer
   whose commas the pieces cannot give (see the writing guide).

To test that the review still works, plant a few known errors with `--planted <file>` (a list of
`{id, file, where, field, old, new}`, kept outside the repository) and count them with
`review.py score <planted file> <result.json>`. Planted findings get `"outcome": "seeded"`.

## Changing a reviewed lesson
`check_content.py` refuses a lesson whose text differs from its record. Review the changed parts again with
`review.py folder ... --changed`, then `record` the result. Never edit a record by hand.

`render.py <code>...` prints lessons as a readable page.

## Releasing a batch
An admin loads the folder and publishes the topics:

    learning-grammar load content/grammar
    learning-grammar publish --batch <name> <codes>

After a lesson has been published, a change needs a higher `version`.
