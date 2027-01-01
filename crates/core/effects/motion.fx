# Efectos de transformación: la lógica está en motion.rs

@effect mv_shake "Sacudida" motion
@motion
@param amt float "Intensidad %" 100 0 300
@param freq float "Velocidad" 6 0.1 40
@param dx float "Horizontal" 30 0 600
@param dy float "Vertical" 30 0 600
@param ang float "Rotación" 3 0 180
@param zm float "Zoom %" 0 0 100
@param sd float "Variación" 0 0 99
@end
@effect mv_jitter "Temblor por pasos" motion
@motion
@param amt float "Intensidad %" 100 0 300
@param freq float "Saltos por segundo" 12 0.5 60
@param dx float "Horizontal" 14 0 600
@param dy float "Vertical" 14 0 600
@param ang float "Rotación" 2 0 180
@param sd float "Variación" 0 0 99
@end
@effect mv_sway "Oscilar" motion
@motion
@param freq float "Ciclos por segundo" 0.8 0 30
@param dist float "Distancia" 60 0 2000
@param ang angle "Dirección" 90
@param turn float "Balanceo" 0 -360 360
@param ph angle "Fase" 0
@param dec float "Amortiguar" 0 0 100
@param wave enum "Forma" 0 Suave|Triangular|Cuadrada
@end
@effect mv_spin "Giro continuo" motion
@motion
@param rz float "Grados/s Z" 90 -2000 2000
@param ry float "Grados/s Y" 0 -2000 2000
@param rx float "Grados/s X" 0 -2000 2000
@end
@effect mv_pulse "Latido" motion
@motion
@param amt float "Intensidad %" 15 -100 300
@param freq float "Golpes por segundo" 2 0.1 20
@param fall float "Caída" 60 1 200
@end
@effect mv_blink "Parpadeo" motion
@motion
@param freq float "Parpadeos por segundo" 4 0.1 30
@param duty float "Encendido %" 50 1 99
@param min float "Opacidad mínima %" 0 0 100
@param soft bool "Suave" 0
@end
@effect mv_orbit "Órbita" motion
@motion
@param freq float "Vueltas por segundo" 0.5 -20 20
@param rx float "Radio X" 120 0 3000
@param ry float "Radio Y" 120 0 3000
@param rz float "Radio Z" 0 0 3000
@param ph angle "Fase" 0
@end
@effect mv_hop "Botar" motion
@motion
@param freq float "Botes por segundo" 1.5 0.1 20
@param dist float "Altura" 120 0 2000
@param sq float "Aplastar %" 15 0 80
@end
@effect mv_drift "Paneo lento" motion
@motion
@param zm float "Acercamiento %" 15 -90 300
@param to point "Recorrido" 40 0
@param ang float "Rotación" 0 -180 180
@end
@effect mv_in "Entrada" motion
@motion
@param style enum "Estilo" 5 Fundido|Desde abajo|Desde arriba|Desde la derecha|Desde la izquierda|Crecer|Encoger|Girar y crecer|Puerta|Persiana
@param len float "Duración (ms)" 600 30 5000
@param dist float "Distancia" 400 0 4000
@param curve enum "Curva" 1 Suave|Con rebase
@param fade bool "Fundir" 1
@end
@effect mv_out "Salida" motion
@motion
@param style enum "Estilo" 5 Fundido|Hacia abajo|Hacia arriba|Hacia la derecha|Hacia la izquierda|Encoger|Crecer|Girar y encoger|Puerta|Persiana
@param len float "Duración (ms)" 600 30 5000
@param dist float "Distancia" 400 0 4000
@param curve enum "Curva" 0 Suave|Con rebase
@param fade bool "Fundir" 1
@end
