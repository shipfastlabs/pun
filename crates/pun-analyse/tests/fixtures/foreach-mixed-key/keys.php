<?php

declare(strict_types=1);

namespace ForeachMixedKey;

function takesInt(int $i): void
{
}

/** @return list<string> */
function narrowedMixed(mixed $headers): array
{
    $out = [];
    if (! is_array($headers)) {
        return $out;
    }
    foreach ($headers as $name => $value) {
        if (is_string($value)) {
            $out[] = $name.': '.$value;
        }
    }

    return $out;
}

/** @param array<mixed, mixed> $a */
function explicitMixedKey(array $a): string
{
    $out = '';
    foreach ($a as $k => $v) {
        $out .= $k.',';
    }

    return $out;
}

/** @param array<string, mixed> $a */
function stringKeys(array $a): void
{
    foreach ($a as $name => $value) {
        takesInt($name);
    }
}

function plainMixed(mixed $m): string
{
    $out = '';
    foreach ($m as $k => $v) {
        $out .= $k.',';
    }

    return $out;
}

/** @param array<int, mixed> $a */
function intKeys(array $a): void
{
    foreach ($a as $k => $v) {
        takesInt($k);
        \PHPStan\dumpType($k);
    }
}

function narrowedKeyToInt(mixed $m): void
{
    if (! is_array($m)) {
        return;
    }
    foreach ($m as $k => $v) {
        takesInt($k);
        \PHPStan\dumpType($k);
    }
}
