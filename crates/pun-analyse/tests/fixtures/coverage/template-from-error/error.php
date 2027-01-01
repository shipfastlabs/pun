<?php

namespace TemplateFromError;

use function PHPStan\dumpType;

/**
 * @template TKey of array-key
 * @template TValue
 */
class Coll
{
	/** @param array<TKey, TValue> $items */
	public function __construct(public array $items = [])
	{
	}
}

/**
 * @template T
 * @param array<string, T> $items
 * @return Coll<string, T>
 */
function wrap(array $items)
{
	return new Coll($items);
}

/**
 * @template T
 * @param T $item
 * @return list<T>
 */
function one($item)
{
	return [$item];
}

function f(\Missing\Thing $u): void
{
	$x = ['a' => $u->foo()];
	dumpType($x);
	dumpType(wrap($x));
	dumpType(new Coll($x));
	dumpType(one($u->foo()));
	dumpType(wrap(['b' => $u->foo(), 'c' => 1]));
}
