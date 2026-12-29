import './tokens.css';
import { render } from '@solidjs/web';
import { Errored, Loading } from 'solid-js';
import styles from './main.module.css';
import { Router } from './router';

const formatRouteError = (value: unknown): string =>
  value instanceof Error ? value.message : String(value);

render(
  () => (
    <Router>
      {(props) => (
        <Errored
          fallback={(err, reset) => (
            <div role="alert" class={styles.routeError}>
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
