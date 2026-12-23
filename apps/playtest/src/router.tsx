import { RULESET_PRESETS } from '@labyrinth-life/engine';
import { createRouter, defineRoutes, useNavigate, useSearchParams } from '@solidjs/router';
import { BalanceLabModal } from './components/BalanceLabModal';
import { PlayPage } from './pages/PlayPage';
import playStyles from './pages/PlayPage.module.css';
import { SettingsPage } from './pages/SettingsPage';
import { SplashPage } from './pages/SplashPage';
import { labSearchSchema, playSearchSchema } from './search';

function BalanceLabRoute() {
  const [search, setSearch] = useSearchParams(paths.lab);
  const navigate = useNavigate();

  const defaultPresetA = RULESET_PRESETS[0]!.id;
  const defaultPresetB = RULESET_PRESETS[1]!.id;

  return (
    <div class={playStyles.labPageBackdrop}>
      <BalanceLabModal
        games={search.games ?? 20}
        players={search.players ?? 3}
        difficulty={search.ai ?? 'az-casual'}
        presetA={
          search.a && RULESET_PRESETS.some((r) => r.id === search.a) ? search.a : defaultPresetA
        }
        presetB={
          search.b && RULESET_PRESETS.some((r) => r.id === search.b) ? search.b : defaultPresetB
        }
        closeHref={paths()}
        onUpdateParams={(patch) => setSearch(patch, { replace: true })}
        onClose={() => navigate(paths())}
      />
    </div>
  );
}

const routes = defineRoutes([
  {
    path: '/',
    component: SplashPage,
  },
  {
    path: '/settings',
    search: playSearchSchema,
    component: SettingsPage,
  },
  {
    path: '/play',
    search: playSearchSchema,
    component: PlayPage,
  },
  {
    path: '/lab',
    search: labSearchSchema,
    component: BalanceLabRoute,
  },
]);

export const Router = createRouter({ routes });
export const { paths } = Router;
