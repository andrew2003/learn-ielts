import type { ReactNode } from "react";

export interface TableColumn {
  key: string;
  header: ReactNode;
}

export interface TableProps {
  caption: ReactNode;
  regionLabel: string;
  columns: TableColumn[];
  rows: { id: string; cells: Record<string, ReactNode> }[];
}

export function Table({ caption, regionLabel, columns, rows }: TableProps) {
  return (
    <div className="ui-table-region" role="region" aria-label={regionLabel} tabIndex={0}>
      <table className="ui-table">
        <caption>{caption}</caption>
        <thead>
          <tr>
            {columns.map((column) => (
              <th key={column.key} scope="col">
                {column.header}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.id}>
              {columns.map((column, index) =>
                index === 0 ? (
                  <th key={column.key} scope="row">
                    {row.cells[column.key]}
                  </th>
                ) : (
                  <td key={column.key}>{row.cells[column.key]}</td>
                ),
              )}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
