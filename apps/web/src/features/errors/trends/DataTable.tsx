import { useTranslation } from "react-i18next";

export interface DataTableProps {
  caption: string;
  columns: readonly string[];
  rows: readonly (readonly string[])[];
}

/** The text alternative of a chart: the same numbers in a real table. */
export function DataTable({ caption, columns, rows }: DataTableProps) {
  const { t } = useTranslation("errors");
  return (
    <details>
      <summary>{t("trends.showTable")}</summary>
      <table className="error-table">
        <caption>{caption}</caption>
        <thead>
          <tr>
            {columns.map((column) => (
              <th key={column} scope="col">
                {column}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row, index) => (
            <tr key={`${row[0] ?? ""}-${String(index)}`}>
              {row.map((value, at) => (
                <td key={`${columns[at] ?? ""}-${String(at)}`}>{value}</td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </details>
  );
}
