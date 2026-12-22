import { Navigate, Outlet, createBrowserRouter, createMemoryRouter } from "react-router";
import type { RouteObject } from "react-router";

import { RequireSession } from "../api/session";
import { AccountPage } from "../features/account/AccountPage";
import { DevicesPage } from "../features/account/DevicesPage";
import { LoginPage } from "../features/auth/LoginPage";
import { MorePage, PracticePage } from "../features/coming-soon/ListPages";
import { NotFoundPage } from "../features/coming-soon/NotFoundPage";
import { SoonPage } from "../features/coming-soon/SoonPage";
import { CollocationPage } from "../features/collocations/CollocationPage";
import { PracticeRoute } from "../features/collocations/PracticePage";
import { StudyPage } from "../features/collocations/StudyPage";
import { DevComponentsPage } from "../features/dev-components/DevComponentsPage";
import { ErrorBookRedirect, ErrorBookRoute } from "../features/errors/ErrorBookPage";
import { PatternDetailPage } from "../features/errors/PatternDetailPage";
import { HomePage } from "../features/home/HomePage";
import { GuidedPage } from "../features/listening/guided/GuidedPage";
import { DrillRoute } from "../features/listening/drills/DrillPage";
import { DictationPage } from "../features/listening/dictation/DictationPage";
import { ListeningRoute } from "../features/listening/page/ListeningPage";
import { SentenceToolPage } from "../features/listening/sentence-tool/SentenceToolPage";
import { ShadowingPage } from "../features/listening/shadowing/ShadowingPage";
import { DiagnosisQuestionPage } from "../features/diagnosis/DiagnosisQuestionPage";
import { DiagnosisQueuePage } from "../features/diagnosis/DiagnosisQueuePage";
import { LibraryPage } from "../features/library/LibraryPage";
import { TestPage } from "../features/library/TestPage";
import { TestSetPage } from "../features/library/TestSetPage";
import { ImportDetailPage } from "../features/import/ImportDetailPage";
import { ImportPage } from "../features/import/ImportPage";
import { ReviewPage } from "../features/import/review/ReviewPage";
import { RoundPage } from "../features/games/RoundPage";
import { GrammarRedirect, GrammarRoute } from "../features/grammar/GrammarPage";
import { LessonRoute, ReviewRoute } from "../features/grammar/LessonPage";
import { OnboardingPage } from "../features/onboarding/OnboardingPage";
import { GrammarGamePage } from "../features/grammar/games/GrammarGamePage";
import { PlacementPage } from "../features/grammar/PlacementPage";
import { PrivacyPage } from "../features/settings/PrivacyPage";
import { SettingsPage } from "../features/settings/SettingsPage";
import { CardPage } from "../features/vocab/CardPage";
import { DeckPage } from "../features/vocab/DeckPage";
import { ImportListPage } from "../features/vocab/ImportListPage";
import { SessionPage } from "../features/vocab/SessionPage";
import { VocabularyRedirect, VocabularyRoute } from "../features/vocab/VocabularyPage";
import { AppShell } from "./AppShell";
import { AuthLayout } from "./AuthLayout";
import { SOON_ROUTES } from "./nav-config";

export const routes: RouteObject[] = [
  {
    element: (
      <RequireSession>
        <Outlet />
      </RequireSession>
    ),
    children: [
      {
        path: "/exam/:attemptId",
        lazy: async () => ({ Component: (await import("../features/room/RoomPage")).RoomPage }),
      },
      {
        path: "/practice/:attemptId",
        lazy: async () => ({ Component: (await import("../features/room/RoomPage")).RoomPage }),
      },
    ],
  },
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
          { path: "/import", element: <ImportPage /> },
          { path: "/import/:importId", element: <ImportDetailPage /> },
          { path: "/import/:importId/preview", element: <ReviewPage /> },
          { path: "/library", element: <LibraryPage /> },
          { path: "/library/tests/:testId", element: <TestPage /> },
          { path: "/library/sets/:setId", element: <TestSetPage /> },
          {
            path: "/attempts/:attemptId/result",
            lazy: async () => ({
              Component: (await import("../features/result/ResultPage")).ResultPage,
            }),
          },
          { path: "/listening", element: <Navigate to="/listening/learn" replace /> },
          { path: "/listening/guided", element: <GuidedPage /> },
          { path: "/listening/:tab", element: <ListeningRoute /> },
          { path: "/listening/drills/:kind", element: <DrillRoute /> },
          { path: "/listening/sections/:sectionId", element: <SentenceToolPage /> },
          { path: "/listening/sections/:sectionId/shadowing", element: <ShadowingPage /> },
          { path: "/attempts/:attemptId/diagnosis", element: <DiagnosisQueuePage /> },
          {
            path: "/attempts/:attemptId/diagnosis/:questionId",
            element: <DiagnosisQuestionPage />,
          },
          { path: "/listening/sections/:sectionId/dictation", element: <DictationPage /> },
          { path: "/error-book", element: <ErrorBookRedirect /> },
          { path: "/error-book/patterns/:patternId", element: <PatternDetailPage /> },
          { path: "/error-book/:tab", element: <ErrorBookRoute /> },
          { path: "/grammar", element: <GrammarRedirect /> },
          { path: "/welcome", element: <OnboardingPage /> },
          { path: "/grammar/placement", element: <PlacementPage /> },
          { path: "/grammar/play/:game/:topicCode", element: <GrammarGamePage /> },
          { path: "/grammar/:tab", element: <GrammarRoute /> },
          { path: "/grammar/lesson/:topicCode", element: <LessonRoute /> },
          { path: "/grammar/review/:topicCode", element: <ReviewRoute /> },
          { path: "/vocabulary", element: <VocabularyRedirect /> },
          { path: "/vocabulary/:tab", element: <VocabularyRoute /> },
          { path: "/vocabulary/review", element: <SessionPage /> },
          { path: "/vocabulary/play/:kind", element: <RoundPage /> },
          { path: "/vocabulary/words/import", element: <ImportListPage /> },
          { path: "/vocabulary/words/:cardId", element: <CardPage /> },
          { path: "/vocabulary/decks/:deckId", element: <DeckPage /> },
          { path: "/vocabulary/collocations/study", element: <StudyPage /> },
          { path: "/vocabulary/collocations/practice/:kind", element: <PracticeRoute /> },
          { path: "/vocabulary/collocations/:collocationId", element: <CollocationPage /> },
          { path: "/settings", element: <SettingsPage /> },
          { path: "/settings/privacy", element: <PrivacyPage /> },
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
