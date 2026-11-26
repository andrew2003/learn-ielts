import { Component } from "react";
import type { ReactNode } from "react";

import { QueryError } from "./QueryError";

interface Props {
  children: ReactNode;
}
interface State {
  error: unknown;
  failed: boolean;
}

/** A page that throws shows the system error state; the shell around it keeps working. */
export class RouteErrorBoundary extends Component<Props, State> {
  override state: State = { error: null, failed: false };

  static getDerivedStateFromError(error: unknown): State {
    return { error, failed: true };
  }

  override render() {
    if (this.state.failed) {
      return (
        <QueryError
          error={this.state.error}
          onRetry={() => {
            this.setState({ error: null, failed: false });
          }}
        />
      );
    }
    return this.props.children;
  }
}
