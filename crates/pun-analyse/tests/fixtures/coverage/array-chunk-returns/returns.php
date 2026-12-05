<?php

declare(strict_types=1);

namespace ArrayChunkReturns;

/**
 * @param non-empty-list<int> $rows
 */
function lastChunkSize(array $rows): int
{
    foreach (array_chunk($rows, 2) as $chunk) {
        $size = count($chunk);
    }

    return $size;
}

/**
 * @param list<int> $list
 * @param non-empty-list<int> $nonEmptyList
 * @param array<string, int> $map
 * @param non-empty-array<string, int> $nonEmptyMap
 */
function types(array $list, array $nonEmptyList, array $map, array $nonEmptyMap, bool $preserve): void
{
    \PHPStan\dumpType(array_chunk($list, 2));
    \PHPStan\dumpType(array_chunk($nonEmptyList, 2));
    \PHPStan\dumpType(array_chunk($nonEmptyList, 2, true));
    \PHPStan\dumpType(array_chunk($map, 2));
    \PHPStan\dumpType(array_chunk($map, 2, true));
    \PHPStan\dumpType(array_chunk($nonEmptyMap, 2));
    \PHPStan\dumpType(array_chunk($nonEmptyMap, 2, true));
    \PHPStan\dumpType(array_chunk($nonEmptyMap, 2, $preserve));
}
