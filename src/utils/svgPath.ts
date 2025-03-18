// import

import { degToRad } from './geometry';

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
};

export type PathCommand = PathCommands[keyof PathCommands];

// class

export class SvgPath {
  private path: PathCommand[];

  constructor(path: PathCommand[] = []) {
    this.path = path;
  }

  toString(): string {
    return this.path.map(cmd => cmd.join(' ')).join(' ');
  }

  toJson(): string {
    return JSON.stringify(this.path.map(cmd => cmd.join(' ')));
  }

  toArray(): PathCommand[] {
    return this.path.slice();
  }

  clone(): SvgPath {
    return new SvgPath(this.toArray());
  }

  /* basic methods */

  moveTo(x: number, y: number): this {
    this.path.push(['M', x, y]);
    return this;
  }

  moveBy(x: number, y: number): this {
    this.path.push(['m', x, y]);
    return this;
  }

  lineTo(x: number, y: number): this {
    this.path.push(['L', x, y]);
    return this;
  }

  lineBy(x: number, y: number): this {
    this.path.push(['l', x, y]);
    return this;
  }

  horizontalLineTo(x: number): this {
    this.path.push(['H', x]);
    return this;
  }

  horizontalLineBy(x: number): this {
    this.path.push(['h', x]);
    return this;
  }

  verticalLineTo(y: number): this {
    this.path.push(['V', y]);
    return this;
  }

  verticalLineBy(y: number): this {
    this.path.push(['v', y]);
    return this;
  }

  cubicBezierCurveTo(
    x1: number, y1: number,
    x2: number, y2: number,
    x: number, y: number,
  ): this {
    this.path.push(['C', x1, y1, x2, y2, x, y]);
    return this;
  }

  cubicBezierCurveBy(
    x1: number, y1: number,
    x2: number, y2: number,
    x: number, y: number,
  ): this {
    this.path.push(['c', x1, y1, x2, y2, x, y]);
    return this;
  }

  smoothCubicBezierCurveTo(
    x2: number, y2: number,
    x: number, y: number,
  ): this {
    this.path.push(['S', x2, y2, x, y]);
    return this;
  }

  smoothCubicBezierCurveBy(
    x2: number, y2: number,
    x: number, y: number,
  ): this {
    this.path.push(['s', x2, y2, x, y]);
    return this;
  }

  quadraticBezierCurveTo(
    x1: number, y1: number,
    x: number, y: number,
  ): this {
    this.path.push(['Q', x1, y1, x, y]);
    return this;
  }

  quadraticBezierCurveBy(
    x1: number, y1: number,
    x: number, y: number,
  ): this {
    this.path.push(['q', x1, y1, x, y]);
    return this;
  }

  smoothQuadraticBezierCurveTo(x: number, y: number): this {
    this.path.push(['T', x, y]);
    return this;
  }

  smoothQuadraticBezierCurveBy(x: number, y: number): this {
    this.path.push(['t', x, y]);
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
    return this;
  }

  closePath(): this {
    this.path.push(['Z']);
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
    const lastCommand = this.path[this.path.length - 1];

    if (!lastCommand || lastCommand.length !== 3) {
      throw new Error('Invalid last command for moveByTurn');
    }

    const lastAngle = Math.atan2(lastCommand[2], lastCommand[1]);
    return this.moveByAngle(lastAngle + angle, distance);
  }

  lineByTurn(angle: number, distance: number): this {
    const lastCommand = this.path[this.path.length - 1];

    if (!lastCommand || lastCommand.length !== 3) {
      throw new Error('Invalid last command for lineByTurn');
    }

    const lastAngle = Math.atan2(lastCommand[2], lastCommand[1]);
    return this.lineByAngle(lastAngle + angle, distance);
  }

  moveByToward(x: number, y: number, distance: number): this {
    const angle = Math.atan2(y, x);
    const xOffset = Math.cos(degToRad(angle)) * distance;
    const yOffset = Math.sin(degToRad(angle)) * distance;
    this.path.push(['m', xOffset, yOffset]);
    return this;
  }

  lineByToward(x: number, y: number, distance: number): this {
    const angle = Math.atan2(y, x);
    const xOffset = Math.cos(degToRad(angle)) * distance;
    const yOffset = Math.sin(degToRad(angle)) * distance;
    this.path.push(['l', xOffset, yOffset]);
    return this;
  }
}

// export

export const createSvgPath = () => {
  return new SvgPath();
};
