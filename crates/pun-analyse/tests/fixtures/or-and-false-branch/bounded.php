<?php

declare(strict_types=1);

/** @phpstan-assert-if-false =0|1 $x */
function zeroOr1(int $x, bool $flag): bool
{
    return $flag || ($x !== 0 && $x !== 1);
}

/** @phpstan-assert-if-false =0|2 $x */
function zeroOr2(int $x, bool $flag): bool
{
    return $flag || ($x !== 0 && $x !== 2);
}

/** @phpstan-assert-if-false =0|3 $x */
function zeroOr3(int $x, bool $flag): bool
{
    return $flag || ($x !== 0 && $x !== 3);
}

/** @phpstan-assert-if-false =0|4 $x */
function zeroOr4(int $x, bool $flag): bool
{
    return $flag || ($x !== 0 && $x !== 4);
}

/** @phpstan-assert-if-false =0|5 $x */
function zeroOr5(int $x, bool $flag): bool
{
    return $flag || ($x !== 0 && $x !== 5);
}

/** @phpstan-assert-if-false =0|6 $x */
function zeroOr6(int $x, bool $flag): bool
{
    return $flag || ($x !== 0 && $x !== 6);
}

/** @phpstan-assert-if-false =0|7 $x */
function zeroOr7(int $x, bool $flag): bool
{
    return $flag || ($x !== 0 && $x !== 7);
}

/** @phpstan-assert-if-false =0|8 $x */
function zeroOr8(int $x, bool $flag): bool
{
    return $flag || ($x !== 0 && $x !== 8);
}

/** @phpstan-assert-if-false =0|9 $x */
function zeroOr9(int $x, bool $flag): bool
{
    return $flag || ($x !== 0 && $x !== 9);
}

/** @phpstan-assert-if-false =0|10 $x */
function zeroOr10(int $x, bool $flag): bool
{
    return $flag || ($x !== 0 && $x !== 10);
}

/** @phpstan-assert-if-false =0|11 $x */
function zeroOr11(int $x, bool $flag): bool
{
    return $flag || ($x !== 0 && $x !== 11);
}

/** @phpstan-assert-if-false =0|12 $x */
function zeroOr12(int $x, bool $flag): bool
{
    return $flag || ($x !== 0 && $x !== 12);
}

/** @phpstan-assert-if-false =0|13 $x */
function zeroOr13(int $x, bool $flag): bool
{
    return $flag || ($x !== 0 && $x !== 13);
}

function distinctConditions(int $x, ?int $y, bool $f1, bool $f2, bool $f3, bool $f4, bool $f5, bool $f6, bool $f7, bool $f8, bool $f9, bool $f10, bool $f11, bool $f12, bool $f13): ?int
{
    if ((zeroOr1($x, $f1) || zeroOr2($x, $f2) || zeroOr3($x, $f3) || zeroOr4($x, $f4) || zeroOr5($x, $f5) || zeroOr6($x, $f6) || zeroOr7($x, $f7) || zeroOr8($x, $f8) || zeroOr9($x, $f9) || zeroOr10($x, $f10) || zeroOr11($x, $f11) || zeroOr12($x, $f12) || zeroOr13($x, $f13)) && $y === null) {
        return null;
    }

    if ($x === 5) {
        \PHPStan\dumpType($y);
    }

    return $y;
}
