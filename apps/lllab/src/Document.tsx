import { HydrationScript, type JSX } from '@solidjs/web';

export default function Document(props: { children?: JSX.Element }) {
  return (
    <html lang="en">
      <head>
        <meta charset="utf-8" />
        <meta name="viewport" content="width=device-width, initial-scale=1.0" />
        <meta name="theme-color" content="#f2f3f2" />
        <link
          rel="icon"
          type="image/svg+xml"
          href="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'%3E%3Cpolygon points='16,2 28,9 28,23 16,30 4,23 4,9' fill='%231a1e1d'/%3E%3Cpolygon points='16,6 24.6,11 24.6,21 16,26 7.4,21 7.4,11' fill='%23ffffff'/%3E%3Ccircle cx='16' cy='16' r='3.6' fill='%231b5e7a'/%3E%3C/svg%3E"
        />
        <title>LLLab</title>
        <HydrationScript />
      </head>
      <body>{props.children}</body>
    </html>
  );
}
