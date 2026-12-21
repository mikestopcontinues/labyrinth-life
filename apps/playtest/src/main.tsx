import { initEngine } from '@labyrinth-life/engine';
import '@labyrinth-life/ui/tokens.css';
import { render } from '@solidjs/web';
import { App } from './App';
import { Router } from './router';
import './tokens.css';

void initEngine({ alphazeroWeightsUrl: '/models/alphazero-generalist-v8.laz' }).then(() => {
  render(
    () => <Router>{(routeProps) => <App>{routeProps.children}</App>}</Router>,
    document.getElementById('root')!,
  );
});
