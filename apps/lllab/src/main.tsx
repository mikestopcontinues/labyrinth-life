import { render } from '@solidjs/web';
import App from './App';

const root = document.getElementById('root');
if (!root) {
  throw new Error('Missing #root mount element in index.html');
}

render(() => <App />, root);
