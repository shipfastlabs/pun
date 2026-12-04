<?php

declare(strict_types=1);

class Foo {}

// #202: the falsey scope of `(A || B) && (C || D)` knows only that one of the two groups is false
function parseRow(mixed $count, mixed $weight): string
{
    if ((!is_numeric($count) || (float) $count === 0.0) && (!is_numeric($weight) || (float) $weight === 0.0)) {
        return 'empty';
    }

    if (!is_numeric($weight)) {
        return 'invalid weight: ' . ($weight ?? 'none');
    }

    return 'ok';
}

// A non-numeric value of one side proves that side true, so the other side is false
function disjunctionSides(mixed $count, mixed $weight): void
{
    if ((!is_numeric($count) || (float) $count === 0.0) && (!is_numeric($weight) || (float) $weight === 0.0)) {
        return;
    }

    \PHPStan\dumpType($count);
    \PHPStan\dumpType($weight);

    if (!is_numeric($weight)) {
        \PHPStan\dumpType($count);
        \PHPStan\dumpType($weight);
    }

    if (!is_numeric($count)) {
        \PHPStan\dumpType($count);
        \PHPStan\dumpType($weight);
    }
}

function plainSides(mixed $count, mixed $weight): void
{
    if (!is_numeric($count) && !is_numeric($weight)) {
        return;
    }

    if (!is_numeric($weight)) {
        \PHPStan\dumpType($count);
        \PHPStan\dumpType($weight);
    }
}

function oneDisjunctionSide(mixed $count, ?int $weight): void
{
    if ((!is_numeric($count) || (float) $count === 0.0) && $weight === null) {
        return;
    }

    if ($weight === null) {
        \PHPStan\dumpType($count);
    }

    if (!is_numeric($count)) {
        \PHPStan\dumpType($weight);
    }
}

// A string that is not null is not yet truthy: `$x` may be '' or '0', so `$y === null` stays possible
function truthySide(?string $x, ?int $y): ?int
{
    if ($x && $y === null) {
        return null;
    }

    if ($x !== null) {
        \PHPStan\dumpType($y);
    }

    return $y;
}

// A value of the side's true type proves the side true, even where its false type cannot be written
function isIntOnMixed(mixed $x, ?int $y): ?int
{
    if (is_int($x) && $y === null) {
        return null;
    }

    if ($x === 1) {
        \PHPStan\dumpType($y);
    }

    return $y;
}

function instanceofOnMixed(mixed $x, ?int $y): ?int
{
    if ($x instanceof Foo && $y === null) {
        return null;
    }

    if ($x instanceof Foo) {
        \PHPStan\dumpType($y);
    }

    return $y;
}

function emptyStringLiteral(string $s, ?int $y): ?int
{
    if ($s === '' && $y === null) {
        return null;
    }

    if ($s === '') {
        \PHPStan\dumpType($y);
    }

    return $y;
}

/** @phpstan-assert-if-false =0|1 $x */
function zeroOrOne(int $x, bool $flag): bool
{
    return $flag || ($x !== 0 && $x !== 1);
}

// The same condition from every operand is one condition, not 2^40 clauses of the guard's negation
function repeatedCondition(int $x, ?int $y, bool $f0, bool $f1, bool $f2, bool $f3, bool $f4, bool $f5, bool $f6, bool $f7, bool $f8, bool $f9, bool $f10, bool $f11, bool $f12, bool $f13, bool $f14, bool $f15, bool $f16, bool $f17, bool $f18, bool $f19, bool $f20, bool $f21, bool $f22, bool $f23, bool $f24, bool $f25, bool $f26, bool $f27, bool $f28, bool $f29, bool $f30, bool $f31, bool $f32, bool $f33, bool $f34, bool $f35, bool $f36, bool $f37, bool $f38, bool $f39): ?int
{
    if ((zeroOrOne($x, $f0) || zeroOrOne($x, $f1) || zeroOrOne($x, $f2) || zeroOrOne($x, $f3) || zeroOrOne($x, $f4) || zeroOrOne($x, $f5) || zeroOrOne($x, $f6) || zeroOrOne($x, $f7) || zeroOrOne($x, $f8) || zeroOrOne($x, $f9) || zeroOrOne($x, $f10) || zeroOrOne($x, $f11) || zeroOrOne($x, $f12) || zeroOrOne($x, $f13) || zeroOrOne($x, $f14) || zeroOrOne($x, $f15) || zeroOrOne($x, $f16) || zeroOrOne($x, $f17) || zeroOrOne($x, $f18) || zeroOrOne($x, $f19) || zeroOrOne($x, $f20) || zeroOrOne($x, $f21) || zeroOrOne($x, $f22) || zeroOrOne($x, $f23) || zeroOrOne($x, $f24) || zeroOrOne($x, $f25) || zeroOrOne($x, $f26) || zeroOrOne($x, $f27) || zeroOrOne($x, $f28) || zeroOrOne($x, $f29) || zeroOrOne($x, $f30) || zeroOrOne($x, $f31) || zeroOrOne($x, $f32) || zeroOrOne($x, $f33) || zeroOrOne($x, $f34) || zeroOrOne($x, $f35) || zeroOrOne($x, $f36) || zeroOrOne($x, $f37) || zeroOrOne($x, $f38) || zeroOrOne($x, $f39)) && $y === null) {
        return null;
    }

    if ($x === 5) {
        \PHPStan\dumpType($y);
    }

    return $y;
}
