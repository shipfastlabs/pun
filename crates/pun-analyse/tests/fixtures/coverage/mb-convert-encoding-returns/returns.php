<?php

declare(strict_types=1);

namespace MbConvertEncodingReturns;

function takesString(string $value): string
{
    return $value;
}

function convert(string $text): string
{
    return takesString(mb_convert_encoding($text, 'UTF-8', 'UTF-8'));
}

/**
 * @param array<string> $list
 */
function types(string $text, string $from, array $list, mixed $mixed): void
{
    \PHPStan\dumpType(mb_convert_encoding($text, 'UTF-8'));
    \PHPStan\dumpType(mb_convert_encoding($text, 'UTF-8', 'ISO-8859-1'));
    \PHPStan\dumpType(mb_convert_encoding($text, 'UTF-8', null));
    \PHPStan\dumpType(mb_convert_encoding($text, 'UTF-8', 'auto'));
    \PHPStan\dumpType(mb_convert_encoding($text, 'UTF-8', ' AUTO '));
    \PHPStan\dumpType(mb_convert_encoding($text, 'UTF-8', 'UTF-8, ISO-8859-1'));
    \PHPStan\dumpType(mb_convert_encoding($text, 'UTF-8', $from));
    \PHPStan\dumpType(mb_convert_encoding($text, 'UTF-8', []));
    \PHPStan\dumpType(mb_convert_encoding($text, 'UTF-8', ['UTF-8']));
    \PHPStan\dumpType(mb_convert_encoding($text, 'UTF-8', ['UTF-8', 'ISO-8859-1']));
    \PHPStan\dumpType(mb_convert_encoding($text, 'UTF-8', $list));
    \PHPStan\dumpType(mb_convert_encoding($text, 'UTF-8', $mixed));
}
