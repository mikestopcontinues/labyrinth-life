import { RULESET_PRESETS } from '@labyrinth-life/engine';
import { createRouter, defineRoutes, useNavigate, useSearchParams } from '@solidjs/router';
import { createContext, useContext } from 'solid-js';
import { BalanceLabModal } from './components/BalanceLabModal';
import { labSearchSchema, playtestSearchSchema } from './search';

export const BoardReturnHrefContext = createContext<() => string>(() => '/');

function BalanceLabRoute() {
  const [search, setSearch] = useSearchParams(paths.lab);
  const navigate = useNavigate();
  const boardHref = useContext(BoardReturnHrefContext);

  const defaultPresetA = RULESET_PRESETS[0]!.id;
  const defaultPresetB = RULESET_PRESETS[1]!.id;

  return (
    <BalanceLabModal
      games={search.games ?? 20}
      players={search.players ?? 3}
      difficulty={search.ai ?? 'medium'}
      presetA={
        search.a && RULESET_PRESETS.some((r) => r.id === search.a) ? search.a : defaultPresetA
      }
      presetB={
        search.b && RULESET_PRESETS.some((r) => r.id === search.b) ? search.b : defaultPresetB
      }
      closeHref={boardHref()}
      onUpdateParams={(patch) => setSearch(patch, { replace: true })}
      onClose={() => navigate(boardHref())}
    />
  );
}

const routes = defineRoutes([
  {
    path: '/',
    search: playtestSearchSchema,
    component: () => null,
  },
  {
    path: '/lab',
    search: labSearchSchema,
    component: BalanceLabRoute,
  },
]);

export const Router = createRouter({ routes });
export const { paths } = Router;
