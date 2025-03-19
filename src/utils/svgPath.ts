// import

import { degToRad, pointAngle, type Point } from './geometry';

// types

export type PathCommands = {
  moveTo: ['M', number, number];
  moveBy: ['m', number, number];

  lineTo: ['L', number, number];
  lineBy: ['l', number, number];

  horizontalLineTo: ['H', number];
  horizontalLineBy: ['h', number];

  verticalLineTo: ['V', number];
  verticalLineBy: ['v', number];

  cubicBezierCurveTo: ['C', number, number, number, number, number, number];
  cubicBezierCurveBy: ['c', number, number, number, number, number, number];

  smoothCubicBezierCurveTo: ['S', number, number, number, number];
  smoothCubicBezierCurveBy: ['s', number, number, number, number];

  quadraticBezierCurveTo: ['Q', number, number, number, number];
  quadraticBezierCurveBy: ['q', number, number, number, number];

  smoothQuadraticBezierCurveTo: ['T', number, number];
  smoothQuadraticBezierCurveBy: ['t', number, number];

  ellipticalArcCurveTo: ['A', number, number, number, number, number, number, number];
  ellipticalArcCurveBy: ['a', number, number, number, number, number, number, number];

  closePath: ['Z'];
  closePathAlias: ['z'];
};

export type PathCommand = PathCommands[keyof PathCommands];

// class

export class SvgPath {
  private path: PathCommand[];
  private angle: number = 0;
  private point: Point = [0, 0];

  constructor(path: PathCommand[] = []) {
    this.path = path;
    this.update();
  }

  toString(): string {
    return this.path.map(cmd => cmd.join(' ')).join(' ');
  }

  toJson(): string {
    return JSON.stringify(this.path.map(cmd => cmd.join(' ')));
  }

  toArray(): PathCommand[] {
    return this.path.slice().map(cmd => cmd.slice() as PathCommand);
  }

  clone(): SvgPath {
    return new SvgPath(this.toArray());
  }

  /* manage angle */

  private update(): void {
    const cmd = this.path[this.path.length - 1];
    const prev = this.path[this.path.length - 2];
    if (!cmd) return;

    if (!prev) {
      if (cmd[0] !== 'M' && cmd[0] !== 'm')
        throw new Error('Must start with move command');

      this.angle = 0;
      this.point = [cmd[1], cmd[2]];

      return;
    }

    // FIXME: Advanced methods are not implemented
    // Must track the angle and point after each command
    // Guaranteed to have at least two commands
    // And to start path with a move command

    // 1. absolute commands reset point
    // 2. relative commands update point
  }

  /* basic methods */

  moveTo(x: number, y: number): this {
    this.path.push(['M', x, y]);
    this.update();
    return this;
  }

  moveBy(x: number, y: number): this {
    this.path.push(['m', x, y]);
    this.update();
    return this;
  }

  lineTo(x: number, y: number): this {
    this.path.push(['L', x, y]);
    this.update();
    return this;
  }

  lineBy(x: number, y: number): this {
    this.path.push(['l', x, y]);
    this.update();
    return this;
  }

  horizontalLineTo(x: number): this {
    this.path.push(['H', x]);
    this.update();
    return this;
  }

  horizontalLineBy(x: number): this {
    this.path.push(['h', x]);
    this.update();
    return this;
  }

  verticalLineTo(y: number): this {
    this.path.push(['V', y]);
    this.update();
    return this;
  }

  verticalLineBy(y: number): this {
    this.path.push(['v', y]);
    this.update();
    return this;
  }

  cubicBezierCurveTo(
    x1: number, y1: number,
    x2: number, y2: number,
    x: number, y: number,
  ): this {
    this.path.push(['C', x1, y1, x2, y2, x, y]);
    this.update();
    return this;
  }

  cubicBezierCurveBy(
    x1: number, y1: number,
    x2: number, y2: number,
    x: number, y: number,
  ): this {
    this.path.push(['c', x1, y1, x2, y2, x, y]);
    this.update();
    return this;
  }

  smoothCubicBezierCurveTo(
    x2: number, y2: number,
    x: number, y: number,
  ): this {
    this.path.push(['S', x2, y2, x, y]);
    this.update();
    return this;
  }

  smoothCubicBezierCurveBy(
    x2: number, y2: number,
    x: number, y: number,
  ): this {
    this.path.push(['s', x2, y2, x, y]);
    this.update();
    return this;
  }

  quadraticBezierCurveTo(
    x1: number, y1: number,
    x: number, y: number,
  ): this {
    this.path.push(['Q', x1, y1, x, y]);
    this.update();
    return this;
  }

  quadraticBezierCurveBy(
    x1: number, y1: number,
    x: number, y: number,
  ): this {
    this.path.push(['q', x1, y1, x, y]);
    this.update();
    return this;
  }

  smoothQuadraticBezierCurveTo(x: number, y: number): this {
    this.path.push(['T', x, y]);
    this.update();
    return this;
  }

  smoothQuadraticBezierCurveBy(x: number, y: number): this {
    this.path.push(['t', x, y]);
    this.update();
    return this;
  }

  ellipticalArcCurveTo(
    rx: number, ry: number,
    xAxisRotation: number,
    largeArcFlag: number,
    sweepFlag: number,
    x: number, y: number,
  ): this {
    this.path.push(['A', rx, ry, xAxisRotation, largeArcFlag, sweepFlag, x, y]);
    this.update();
    return this;
  }

  ellipticalArcCurveBy(
    rx: number, ry: number,
    xAxisRotation: number,
    largeArcFlag: number,
    sweepFlag: number,
    x: number, y: number,
  ): this {
    this.path.push(['a', rx, ry, xAxisRotation, largeArcFlag, sweepFlag, x, y]);
    this.update();
    return this;
  }

  closePath(): this {
    this.path.push(['Z']);
    this.update();
    return this;
  }

  /* advanced methods */

  moveByAngle(angle: number, distance: number): this {
    return this.moveBy(
      Math.cos(degToRad(angle)) * distance,
      Math.sin(degToRad(angle)) * distance,
    );
  }

  lineByAngle(angle: number, distance: number): this {
    return this.lineBy(
      Math.cos(degToRad(angle)) * distance,
      Math.sin(degToRad(angle)) * distance,
    );
  }

  moveByTurn(angle: number, distance: number): this {
    return this.moveByAngle(this.angle + angle % 360, distance);
  }

  lineByTurn(angle: number, distance: number): this {
    return this.lineByAngle(this.angle + angle % 360, distance);
  }

  moveByToward(x: number, y: number, distance: number): this {
    return this.moveByAngle(pointAngle(this.point, [x, y]), distance);
  }

  lineByToward(x: number, y: number, distance: number): this {
    return this.lineByAngle(pointAngle(this.point, [x, y]), distance);
  }
}

// export

export const createSvgPath = () => {
  return new SvgPath();
};
