<?php

namespace ForeachDimFetch;

function mixedHolder(mixed $argv): void
{
	foreach ($argv as $i => $arg) {
		echo $argv[$i];
		echo $argv['k'];
	}
}

/** @param array<string, string|null> $items */
function arrayHolder(array $items): void
{
	foreach ($items as $key => $item) {
		echo strlen($items[$key]);
	}
}

/** @param \ArrayAccess<string, string|null> $items */
function objectHolder(\ArrayAccess $items): void
{
	foreach ($items as $key => $item) {
		echo strlen($items[$key]);
	}
}

/** @param array<string, string|null>|\ArrayObject<string, string|null> $items */
function unionHolder(array|\ArrayObject $items): void
{
	foreach ($items as $key => $item) {
		echo strlen($items[$key]);
	}
}

final class Point
{
	public int $x = 1;
}

function plainObjects(object $object, Point $point): void
{
	foreach ($object as $key => $value) {
		echo $object[$key];
	}

	foreach ($point as $key => $value) {
		echo $point[$key];
	}
}

/**
 * @param array<string, int>|\Countable $named
 * @param array<string, int>|object $any
 * @return array<int, string>
 */
function unions(array|\Countable $named, array|object $any): array
{
	$result = [];
	foreach ($named as $key => $value) {
		$result[$value] = $key;
	}
	foreach ($any as $key => $value) {
		$result[$value] = $key;
	}

	return $result;
}

function guarded(mixed $values): void
{
	foreach ($values as $key => $value) {
		if (isset($values[$key])) {
			echo $values[$key];
		}
	}
}
