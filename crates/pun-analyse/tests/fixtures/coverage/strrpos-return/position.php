<?php

namespace StrrposReturn;

function position(string $s, $handle): void
{
	echo substr($s, strrpos($s, "\n"));
	echo substr($s, strripos($s, "\n"));
	echo substr($s, strpos($s, "\n"));
	echo substr($s, stripos($s, "\n"));
	echo substr($s, ftell($handle));
	echo substr($s, (int) strrpos($s, "\n"));
}

function kept(string $s): void
{
	$last = strrpos($s, 'x');
	if ($last !== false) {
		echo substr($s, 0, $last);
	}
}
