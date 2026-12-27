import '@lablife/ui/tokens.css';
import './tokens.css';
import { render } from '@solidjs/web';
import { Loading } from 'solid-js';
import { Router } from './router';

render(
  () => <Router>{(props) => <Loading fallback={null}>{props.children}</Loading>}</Router>,
  document.getElementById('root')!,
);
