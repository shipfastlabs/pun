<?php

namespace UnknownClassCallLine;

use Missing\Thing;

function make(): Thing
{
	return new Thing();
}

function f(Thing $t, Thing $u, Thing $v, Thing $w, Thing $x): void
{
	$t
		->first()
		->second();

	echo $u
		->prop
		->other;

	echo $v
		->items['a']
		['b'];

	$w
		->call()();

	$y = $x
		?->go(1,
			2);

	make()
		->map();

	Thing::create()
		->map();

	(
		$t
	)
		->parenthesized();

	(
		$t
	)
		->items[0]
		->inside();
}
