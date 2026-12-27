import '@lablife/ui/tokens.css';
import './tokens.css';
import { render } from '@solidjs/web';
import { Errored, Loading } from 'solid-js';
import { Router } from './router';

const formatRouteError = (value: unknown): string =>
  value instanceof Error ? value.message : String(value);

render(
  () => (
    <Router>
      {(props) => (
        <Errored
          fallback={(err, reset) => (
            <div
              role="alert"
              style={{
                padding: '2rem',
                'font-family': 'var(--font-sans, sans-serif)',
                'text-align': 'center',
              }}
            >
              <h2>Could not load this view</h2>
              <p>{formatRouteError(err())}</p>
              <button type="button" onClick={reset}>
                Retry
              </button>
            </div>
          )}
        >
          <Loading fallback={null}>{props.children}</Loading>
        </Errored>
      )}
    </Router>
  ),
  document.getElementById('root')!,
);
