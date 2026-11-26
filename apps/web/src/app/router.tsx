import { Outlet, createBrowserRouter, createMemoryRouter } from "react-router";
import type { RouteObject } from "react-router";

import { RequireSession } from "../api/session";
import { AccountPage } from "../features/account/AccountPage";
import { DevicesPage } from "../features/account/DevicesPage";
import { LoginPage } from "../features/auth/LoginPage";
import { MorePage, PracticePage } from "../features/coming-soon/ListPages";
import { NotFoundPage } from "../features/coming-soon/NotFoundPage";
import { SoonPage } from "../features/coming-soon/SoonPage";
import { DevComponentsPage } from "../features/dev-components/DevComponentsPage";
import { HomePage } from "../features/home/HomePage";
import { AppShell } from "./AppShell";
import { AuthLayout } from "./AuthLayout";
import { SOON_ROUTES } from "./nav-config";

export const routes: RouteObject[] = [
  {
    element: <AuthLayout />,
    children: [{ path: "/login", element: <LoginPage /> }],
  },
  {
    element: <AppShell />,
    children: [
      { path: "/dev/components", element: <DevComponentsPage /> },
      {
        element: (
          <RequireSession>
            <Outlet />
          </RequireSession>
        ),
        children: [
          { path: "/", element: <HomePage /> },
          { path: "/practice", element: <PracticePage /> },
          { path: "/more", element: <MorePage /> },
          { path: "/account", element: <AccountPage /> },
          { path: "/account/devices", element: <DevicesPage /> },
          ...SOON_ROUTES.map((entry) => ({
            path: entry.path,
            element: <SoonPage titleKey={entry.labelKey} />,
          })),
        ],
      },
      { path: "*", element: <NotFoundPage /> },
    ],
  },
];

export const createAppRouter = () => createBrowserRouter(routes);
export const createTestRouter = (entries: string[]) =>
  createMemoryRouter(routes, { initialEntries: entries });
