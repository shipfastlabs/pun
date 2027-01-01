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
