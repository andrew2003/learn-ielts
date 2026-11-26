import { operationKey, operationsWithAnId } from "./contract";
import type { Operation } from "./contract";
import type { AccessRow } from "./matrix";

export const MATRIX_FILE = "tests/e2e/src/access/matrix.ts";
const TASK_CODE = /^[TS]-[0-9]+-[0-9]+$/;

export const isTaskCode = (value: string): boolean => TASK_CODE.test(value);

/**
 * What is wrong between the contract and the rows, as sentences that say which file to edit.
 * `knownTests` is the list of test titles of `api/*.spec.ts`; leave it out to skip that check.
 */
export function checkAccessRows(
  operations: Operation[],
  rows: readonly AccessRow[],
  knownTests?: readonly string[],
): string[] {
  const problems: string[] = [];
  const withId = operationsWithAnId(operations).map(operationKey);
  const rowKeys = rows.map((row) => row.operation);
  for (const key of withId) {
    if (!rowKeys.includes(key)) {
      problems.push(
        `${key} has an id in its path but no access row. Add a row for it to ${MATRIX_FILE} ` +
          '(`test` with the title of the test where user A gets 404 on user B\'s id, or `deferred: "<task code>"`).',
      );
    }
  }
  for (const row of rows) {
    if (!withId.includes(row.operation)) {
      problems.push(
        `${MATRIX_FILE} has a row for ${row.operation}, but no operation with an id has that name any more. Remove or rename the row.`,
      );
    }
    if (row.deferred !== undefined && !isTaskCode(row.deferred)) {
      problems.push(
        `The row for ${row.operation} is deferred to "${row.deferred}", which is not a task code like T-1-27.`,
      );
    }
    if (row.test !== undefined && knownTests !== undefined && !knownTests.includes(row.test)) {
      problems.push(
        `The row for ${row.operation} names the test "${row.test}", but no test of tests/e2e/api has that title.`,
      );
    }
  }
  return problems;
}
