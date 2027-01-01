<?php

namespace PropertyExistsMixed;

/** @param mixed $event */
function documented($event): void
{
	echo property_exists($event, 'x') ? $event->x : null;
	if (method_exists($event, 'run')) {
		$event->run();
	}
}

function declared(mixed $event): void
{
	if (property_exists($event, 'y')) {
		echo $event->y;
	}
}

function object(object $event): void
{
	echo property_exists($event, 'x') ? $event->x : null;
}

function either(string|object $event): void
{
	if (property_exists($event, 'z')) {
		echo $event->z;
	}
}

class Bag
{
	public int $count = 0;
}

function known(Bag $bag): void
{
	if (property_exists($bag, 'dynamic')) {
		echo $bag->dynamic;
	}
}
