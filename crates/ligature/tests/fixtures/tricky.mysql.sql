-- Notes
-- MySQL 8
-- Nomi in italiano

-- Senza chiave: Una nota
-- su due righe

-- Possiede: Uno per persona

CREATE TABLE `Order` (
    id INT NOT NULL,
    data DATE NOT NULL,
    `select` VARCHAR(50) NOT NULL,
    PRIMARY KEY (id)
) ENGINE=InnoDB;

CREATE TABLE Persona (
    cf CHAR(16) NOT NULL,
    nome VARCHAR(50) NOT NULL,
    cf_capo CHAR(16),
    PRIMARY KEY (cf),
    FOREIGN KEY (cf_capo) REFERENCES Persona (cf)
) ENGINE=InnoDB;

CREATE TABLE Negozio (
    codice INT NOT NULL,
    PRIMARY KEY (codice)
) ENGINE=InnoDB;

CREATE TABLE Articolo (
    sku CHAR(8) NOT NULL,
    prezzo DECIMAL( 10, 2 ) NOT NULL,
    PRIMARY KEY (sku)
) ENGINE=InnoDB;

CREATE TABLE Veicolo (
    targa CHAR(7) NOT NULL,
    anno INT NOT NULL,
    porte INT,
    cilindrata INT,
    moto_anno INT,
    tipo VARCHAR(30) NOT NULL,
    PRIMARY KEY (targa)
) ENGINE=InnoDB;

CREATE TABLE Cerchio (
    id INT NOT NULL,
    colore VARCHAR(50) NOT NULL,
    raggio DOUBLE NOT NULL,
    PRIMARY KEY (id)
) ENGINE=InnoDB;

CREATE TABLE Quadrato (
    id INT NOT NULL,
    colore VARCHAR(50) NOT NULL,
    lato DOUBLE NOT NULL,
    quadrato_colore VARCHAR(50) NOT NULL,
    PRIMARY KEY (id)
) ENGINE=InnoDB;

CREATE TABLE Animale (
    chip INT NOT NULL,
    PRIMARY KEY (chip)
) ENGINE=InnoDB;

CREATE TABLE Senza_chiave (
    id INT NOT NULL,
    cosa VARCHAR(50) NOT NULL,
    PRIMARY KEY (id)
) ENGINE=InnoDB;

CREATE TABLE Riga_ordine (
    numero INT NOT NULL,
    id_order INT NOT NULL,
    quantita INT NOT NULL,
    PRIMARY KEY (numero, id_order),
    FOREIGN KEY (id_order) REFERENCES `Order` (id)
) ENGINE=InnoDB;

CREATE TABLE Passaporto (
    numero CHAR(9) NOT NULL,
    scadenza DATE,
    cf_persona CHAR(16) NOT NULL,
    rilasciato DATE NOT NULL,
    PRIMARY KEY (numero),
    UNIQUE (cf_persona),
    FOREIGN KEY (cf_persona) REFERENCES Persona (cf)
) ENGINE=InnoDB;

CREATE TABLE Cane (
    chip INT NOT NULL,
    razza VARCHAR(50) NOT NULL,
    PRIMARY KEY (chip),
    FOREIGN KEY (chip) REFERENCES Animale (chip)
) ENGINE=InnoDB;

CREATE TABLE Amicizia (
    cf__1 CHAR(16) NOT NULL,
    cf__2 CHAR(16) NOT NULL,
    PRIMARY KEY (cf__1, cf__2),
    FOREIGN KEY (cf__1) REFERENCES Persona (cf),
    FOREIGN KEY (cf__2) REFERENCES Persona (cf)
) ENGINE=InnoDB;

CREATE TABLE Vendita (
    codice_negozio INT NOT NULL,
    sku_articolo CHAR(8) NOT NULL,
    cf_persona CHAR(16) NOT NULL,
    data DATE NOT NULL,
    `order` INT,
    PRIMARY KEY (codice_negozio, sku_articolo, cf_persona, data),
    FOREIGN KEY (codice_negozio) REFERENCES Negozio (codice),
    FOREIGN KEY (sku_articolo) REFERENCES Articolo (sku),
    FOREIGN KEY (cf_persona) REFERENCES Persona (cf)
) ENGINE=InnoDB;
