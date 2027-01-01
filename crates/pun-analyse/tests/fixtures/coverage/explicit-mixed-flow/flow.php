<?php

namespace ExplicitMixedFlow;

function takes(string $s): void
{
}

class Cache
{
	public function get(string $key): mixed
	{
		return null;
	}
}

/** @param array<mixed> $list */
function destructure(mixed $mixed, array $list, Cache $cache): void
{
	[$x, $y] = $mixed;
	takes($x);
	['k' => $k] = $mixed;
	takes($k);
	[$p, $q] = $list;
	takes($p);
	list($z) = $mixed;
	takes($z);
	[$record, $created] = $cache->get('a');
	takes($created);
	[[$deep]] = $mixed;
	takes($deep);
	[, $second] = $mixed;
	takes($second);
}

/** @param array<string> $strings */
function loops(mixed $mixed, array $strings): void
{
	foreach ($mixed as $key => $value) {
		takes($value);
		takes($key);
	}

	foreach ($strings as $string) {
		takes($string);
	}
}

/** @param array<string, string> $messages */
function keys(mixed $success, array $messages): void
{
	if (!isset($messages[$success['Id']])) {
		return;
	}

	echo $success['Id'];
	$message = $messages[$success['Id']];
	$other = $messages[$success['Other']];
}

function plain(mixed $item): void
{
	if (isset($item['Id'])) {
		echo $item['Id'];
	}

	echo $item['Id'];
}

/** @param array<string, string> $messages */
function keyMayBeNull(mixed $row, array $messages, \stdClass $object): void
{
	if (isset($messages[$row['Id']]) && $row['Id'] === null) {
		echo $row['Other'];
	}

	if (!isset($messages[$row['Id']])) {
		return;
	}

	echo $messages[$row['Other']];

	if (isset($messages[$object->id]) && $object->id === null) {
		echo 'null';
	}
}

/** @param array<array<int, string>> $stacks */
function assignedAfterIsset(mixed $mixed, array $stacks, string $name, int $at): void
{
	if (isset($mixed[$at])) {
		$mixed[$at] = 1;
	}
	$mixed->run();

	if (isset($stacks[$name][$at])) {
		$stacks[$name][$at] = 'a'.$stacks[$name][$at];
	}
}
