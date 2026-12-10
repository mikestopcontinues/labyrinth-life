import { initEngine } from '@labyrinth-life/engine';
import { render } from '@solidjs/web';
import { App } from './App';
import './styles.css';

void initEngine({ alphazeroWeightsUrl: '/models/alphazero-generalist-v7.laz' }).then(() => {
  render(() => <App />, document.getElementById('root')!);
});
