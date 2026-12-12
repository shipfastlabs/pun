<?php

declare(strict_types=1);

namespace SpreadIterable;

use function PHPStan\dumpType;

enum Role: string
{
    case Admin = 'admin';
}

/**
 * @template TKey of array-key
 * @template TValue
 */
final class Box
{
    /** @param array<TKey, TValue> $items */
    public function __construct(public array $items)
    {
    }

    /** @param callable(TValue, TKey): mixed $callback */
    public function each(callable $callback): void
    {
    }
}

/**
 * @template TKey of array-key
 * @template TValue
 * @param array<TKey, TValue> $items
 * @return Box<TKey, TValue>
 */
function box(array $items): Box
{
    return new Box($items);
}

/**
 * @param iterable<Role> $iterable
 * @param \Traversable<Role> $traversable
 */
function spreadMixedKeys(iterable $iterable, \Traversable $traversable): void
{
    dumpType([...$iterable]);
    dumpType([...$traversable]);
    dumpType(box([...$iterable]));
    dumpType(box([...$traversable]));
    box([...$iterable])->each(static fn (Role $role): string => $role->value);
}

/**
 * @param iterable<int, Role> $ints
 * @param array<string, Role> $keyed
 * @param iterable<Role> $iterable
 */
function spreadControls(iterable $ints, array $keyed, iterable $iterable): void
{
    dumpType([...$ints]);
    dumpType([...$keyed]);
    dumpType(box([...$keyed]));
    box([...$iterable])->each(static fn (int $role): int => $role);
}
