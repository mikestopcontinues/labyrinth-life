import { BarChart, LineChart, ScatterChart } from 'echarts/charts';
import { GridComponent, MarkPointComponent, TooltipComponent } from 'echarts/components';
import * as echarts from 'echarts/core';
import { CanvasRenderer } from 'echarts/renderers';

echarts.use([
  ScatterChart,
  BarChart,
  LineChart,
  GridComponent,
  TooltipComponent,
  MarkPointComponent,
  CanvasRenderer,
]);

export { echarts };
